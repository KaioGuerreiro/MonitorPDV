use std::time::Duration;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use monitor_vnc::decoders::{
    ENC_COPY_RECT, ENC_DESKTOP_SIZE, ENC_HEXTILE, ENC_RAW, ENC_RRE, ENC_TIGHT, ENC_ZLIB, ENC_ZRLE,
};
use monitor_vnc::des_vnc::vnc_encrypt_challenge;
use monitor_vnc::{test_vnc_connection, VncSession};
use std::io::Write;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mock_vnc_server(
    use_auth: bool,
    password: &'static str,
) -> (u16, tokio::sync::oneshot::Receiver<(u8, u32, u8, u16, u16)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (ev_tx, ev_rx) = tokio::sync::oneshot::channel();

    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        // Send RFB 3.8 banner
        sock.write_all(b"RFB 003.008\n").await.unwrap();
        let mut client_ver = [0u8; 12];
        sock.read_exact(&mut client_ver).await.unwrap();

        if use_auth {
            sock.write_all(&[1, 2]).await.unwrap(); // VNC Auth
            let chosen = sock.read_u8().await.unwrap();
            assert_eq!(chosen, 2);
            let challenge = [7u8; 16];
            sock.write_all(&challenge).await.unwrap();
            let mut resp = [0u8; 16];
            sock.read_exact(&mut resp).await.unwrap();
            let expected = vnc_encrypt_challenge(password, challenge);
            assert_eq!(resp, expected);
            sock.write_u32(0).await.unwrap(); // Auth OK
        } else {
            sock.write_all(&[1, 1]).await.unwrap(); // None
            let chosen = sock.read_u8().await.unwrap();
            assert_eq!(chosen, 1);
            sock.write_u32(0).await.unwrap(); // OK
        }

        let _shared = sock.read_u8().await.unwrap();
        // ServerInit: 64x64 desktop
        sock.write_u16(64).await.unwrap();
        sock.write_u16(64).await.unwrap();
        sock.write_all(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0])
            .await
            .unwrap();
        let name = b"MockPDV";
        sock.write_u32(name.len() as u32).await.unwrap();
        sock.write_all(name).await.unwrap();

        // Read SetPixelFormat (20 bytes) and SetEncodings
        let mut set_pf = [0u8; 20];
        sock.read_exact(&mut set_pf).await.unwrap();
        let mut set_enc_hdr = [0u8; 4];
        sock.read_exact(&mut set_enc_hdr).await.unwrap();
        let n_enc = u16::from_be_bytes([set_enc_hdr[2], set_enc_hdr[3]]) as usize;
        let mut encs = vec![0u8; n_enc * 4];
        sock.read_exact(&mut encs).await.unwrap();

        // Read first FramebufferUpdateRequest
        let mut fbur = [0u8; 10];
        sock.read_exact(&mut fbur).await.unwrap();

        // Send a FramebufferUpdate with 6 rectangles exercising Raw, RRE, Hextile, Zlib, ZRLE, Tight Fill + CopyRect
        sock.write_all(&[0, 0]).await.unwrap();
        sock.write_u16(7).await.unwrap();

        // 1. Raw 2x2 red at (0,0)
        write_rect_hdr(&mut sock, 0, 0, 2, 2, ENC_RAW).await;
        sock.write_all(&[255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255])
            .await
            .unwrap();

        // 2. CopyRect (0,0) -> (2,0) 2x2
        write_rect_hdr(&mut sock, 2, 0, 2, 2, ENC_COPY_RECT).await;
        sock.write_u16(0).await.unwrap();
        sock.write_u16(0).await.unwrap();

        // 3. RRE 4x4 green at (10,10) with 1 blue 2x2 subrect
        write_rect_hdr(&mut sock, 10, 10, 4, 4, ENC_RRE).await;
        sock.write_u32(1).await.unwrap();
        sock.write_all(&[0, 255, 0, 0]).await.unwrap();
        sock.write_all(&[0, 0, 255, 0]).await.unwrap();
        sock.write_u16(1).await.unwrap();
        sock.write_u16(1).await.unwrap();
        sock.write_u16(2).await.unwrap();
        sock.write_u16(2).await.unwrap();

        // 4. Hextile 4x4 magenta solid at (20,20)
        write_rect_hdr(&mut sock, 20, 20, 4, 4, ENC_HEXTILE).await;
        sock.write_u8(0x02).await.unwrap(); // bg specified
        sock.write_all(&[255, 0, 255, 0]).await.unwrap();

        // 5. Zlib 2x2 cyan at (30,30)
        let mut zenc = ZlibEncoder::new(Vec::new(), Compression::default());
        zenc.write_all(&[0, 255, 255, 255].repeat(4)).unwrap();
        let zbytes = zenc.finish().unwrap();
        write_rect_hdr(&mut sock, 30, 30, 2, 2, ENC_ZLIB).await;
        sock.write_u32(zbytes.len() as u32).await.unwrap();
        sock.write_all(&zbytes).await.unwrap();

        // 6. ZRLE solid yellow 8x8 at (40,40)
        let mut zrl = ZlibEncoder::new(Vec::new(), Compression::default());
        zrl.write_all(&[1, 255, 255, 0]).unwrap(); // subenc=1 (solid)
        let zrl_bytes = zrl.finish().unwrap();
        write_rect_hdr(&mut sock, 40, 40, 8, 8, ENC_ZRLE).await;
        sock.write_u32(zrl_bytes.len() as u32).await.unwrap();
        sock.write_all(&zrl_bytes).await.unwrap();

        // 7. Tight Fill white 4x4 at (50,50)
        write_rect_hdr(&mut sock, 50, 50, 4, 4, ENC_TIGHT).await;
        sock.write_all(&[0x80, 255, 255, 255]).await.unwrap();

        // Wait for KeyEvent & PointerEvent from client
        let mut key_ev: Option<(u8, u32)> = None;
        let mut ptr_ev: Option<(u8, u16, u16)> = None;
        while key_ev.is_none() || ptr_ev.is_none() {
            let t = sock.read_u8().await.unwrap();
            match t {
                3 => {
                    let mut rest = [0u8; 9];
                    sock.read_exact(&mut rest).await.unwrap();
                }
                4 => {
                    let mut rest = [0u8; 7];
                    sock.read_exact(&mut rest).await.unwrap();
                    key_ev = Some((rest[0], u32::from_be_bytes([rest[3], rest[4], rest[5], rest[6]])));
                }
                5 => {
                    let mut rest = [0u8; 5];
                    sock.read_exact(&mut rest).await.unwrap();
                    ptr_ev = Some((
                        rest[0],
                        u16::from_be_bytes([rest[1], rest[2]]),
                        u16::from_be_bytes([rest[3], rest[4]]),
                    ));
                }
                _ => break,
            }
        }
        let (kd, ks) = key_ev.unwrap();
        let (bm, px, py) = ptr_ev.unwrap();
        let _ = ev_tx.send((kd, ks, bm, px, py));

        // Send DesktopSize resize 80x60 just to ensure parser handles it too
        sock.write_all(&[0, 0]).await.unwrap();
        sock.write_u16(1).await.unwrap();
        write_rect_hdr(&mut sock, 0, 0, 80, 60, ENC_DESKTOP_SIZE).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    });

    (port, ev_rx)
}

async fn write_rect_hdr(sock: &mut tokio::net::TcpStream, x: u16, y: u16, w: u16, h: u16, enc: i32) {
    sock.write_u16(x).await.unwrap();
    sock.write_u16(y).await.unwrap();
    sock.write_u16(w).await.unwrap();
    sock.write_u16(h).await.unwrap();
    sock.write_i32(enc).await.unwrap();
}

#[tokio::test]
async fn test_vnc_auth_des_all_encodings_and_input() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let probe_port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let _ = sock.write_all(b"RFB 003.008\n").await;
        }
    });
    let probe = test_vnc_connection("127.0.0.1", probe_port).await;
    assert!(probe.ok, "probe falhou: {}", probe.message);

    let (port2, ev_rx2) = spawn_mock_vnc_server(true, "Pdv@1234").await;
    let session = VncSession::spawn("127.0.0.1".to_string(), port2, "Pdv@1234".to_string(), false, false);

    // Wait for initial framebuffer update
    let mut got_pixels = false;
    for _ in 0..50 {
        if let Some(frame) = session.fb.snapshot_always() {
            if frame.width == 64 && frame.height == 64 && frame.data[0] == 255 && frame.data[1] == 0 {
                let px = |x: usize, y: usize| -> [u8; 4] {
                    let o = (y * 64 + x) * 4;
                    frame.data[o..o + 4].try_into().unwrap()
                };
                assert_eq!(px(0, 0), [255, 0, 0, 255]); // Raw red
                assert_eq!(px(2, 0), [255, 0, 0, 255]); // CopyRect red
                assert_eq!(px(10, 10), [0, 255, 0, 255]); // RRE bg green
                assert_eq!(px(11, 11), [0, 0, 255, 255]); // RRE subrect blue
                assert_eq!(px(20, 20), [255, 0, 255, 255]); // Hextile magenta
                assert_eq!(px(30, 30), [0, 255, 255, 255]); // Zlib cyan
                assert_eq!(px(40, 40), [255, 255, 0, 255]); // ZRLE yellow
                assert_eq!(px(50, 50), [255, 255, 255, 255]); // Tight white
                got_pixels = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(got_pixels, "VNC framebuffer deve conter todos os encodings decodificados");

    session.send_key(true, 0x0041); // 'A'
    session.send_pointer(1, 12, 34);

    let (kd, ks, bm, px, py) = tokio::time::timeout(Duration::from_secs(3), ev_rx2)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((kd, ks, bm, px, py), (1, 0x0041, 1, 12, 34));
}

fn write_compact_len(out: &mut Vec<u8>, mut len: usize) {
    let b0 = (len & 0x7F) as u8;
    len >>= 7;
    if len == 0 {
        out.push(b0);
        return;
    }
    out.push(b0 | 0x80);
    let b1 = (len & 0x7F) as u8;
    len >>= 7;
    if len == 0 {
        out.push(b1);
        return;
    }
    out.push(b1 | 0x80);
    out.push(len as u8);
}

#[tokio::test]
async fn test_vnc_large_tight_and_zlib_over_32kb() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        sock.write_all(b"RFB 003.008\n").await.unwrap();
        let mut client_ver = [0u8; 12];
        sock.read_exact(&mut client_ver).await.unwrap();
        sock.write_all(&[1, 1]).await.unwrap(); // None auth
        let _ = sock.read_u8().await.unwrap();
        sock.write_u32(0).await.unwrap(); // OK
        let _ = sock.read_u8().await.unwrap(); // shared

        // ServerInit: 256x128 desktop
        sock.write_u16(256).await.unwrap();
        sock.write_u16(128).await.unwrap();
        sock.write_all(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0])
            .await
            .unwrap();
        let name = b"LargeTest";
        sock.write_u32(name.len() as u32).await.unwrap();
        sock.write_all(name).await.unwrap();

        let mut set_pf = [0u8; 20];
        sock.read_exact(&mut set_pf).await.unwrap();
        let mut set_enc_hdr = [0u8; 4];
        sock.read_exact(&mut set_enc_hdr).await.unwrap();
        let n_enc = u16::from_be_bytes([set_enc_hdr[2], set_enc_hdr[3]]) as usize;
        let mut encs = vec![0u8; n_enc * 4];
        sock.read_exact(&mut encs).await.unwrap();

        let mut fbur = [0u8; 10];
        sock.read_exact(&mut fbur).await.unwrap();

        // Send 2 large rectangles (> 32 KB uncompressed each, heavily compressed so input < 1 chunk)
        sock.write_all(&[0, 0]).await.unwrap();
        sock.write_u16(2).await.unwrap();

        // 1. Tight Basic (Copy filter) 128x128 RGB = 49,152 bytes uncompressed
        let raw_rgb = [12u8, 180u8, 240u8].repeat(128 * 128);
        let mut tight_enc = ZlibEncoder::new(Vec::new(), Compression::best());
        tight_enc.write_all(&raw_rgb).unwrap();
        let tight_z = tight_enc.finish().unwrap();
        assert!(tight_z.len() < 4096, "input deve caber em um único chunk zlib");
        write_rect_hdr(&mut sock, 0, 0, 128, 128, ENC_TIGHT).await;
        let mut tight_hdr = vec![0x00u8]; // BasicCompression, stream 0, Copy filter
        write_compact_len(&mut tight_hdr, tight_z.len());
        sock.write_all(&tight_hdr).await.unwrap();
        sock.write_all(&tight_z).await.unwrap();

        // 2. Zlib 128x128 RGBA = 65,536 bytes uncompressed
        let raw_rgba = [220u8, 60u8, 30u8, 255u8].repeat(128 * 128);
        let mut zlib_enc = ZlibEncoder::new(Vec::new(), Compression::best());
        zlib_enc.write_all(&raw_rgba).unwrap();
        let zlib_z = zlib_enc.finish().unwrap();
        assert!(zlib_z.len() < 4096, "input deve caber em um único chunk zlib");
        write_rect_hdr(&mut sock, 128, 0, 128, 128, ENC_ZLIB).await;
        sock.write_u32(zlib_z.len() as u32).await.unwrap();
        sock.write_all(&zlib_z).await.unwrap();

        tokio::time::sleep(Duration::from_millis(300)).await;
    });

    let session = VncSession::spawn("127.0.0.1".to_string(), port, String::new(), true, false);
    let mut verified = false;
    for _ in 0..60 {
        if let Some(frame) = session.fb.snapshot_always() {
            if frame.width == 256 && frame.height == 128 {
                let px = |x: usize, y: usize| -> [u8; 4] {
                    let o = (y * 256 + x) * 4;
                    frame.data[o..o + 4].try_into().unwrap()
                };
                if px(0, 0) == [12, 180, 240, 255] && px(128, 0) == [220, 60, 30, 255] {
                    assert_eq!(px(127, 127), [12, 180, 240, 255]);
                    assert_eq!(px(255, 127), [220, 60, 30, 255]);
                    verified = true;
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert!(
        verified,
        "Status VNC inesperado: {:?}",
        session.status()
    );
}
