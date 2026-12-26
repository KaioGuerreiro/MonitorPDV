use std::time::Duration;

use monitor_core::{DvrConfig, DvrPreset};
use monitor_media::mf_decoder::{MfVideoDecoder, VideoCodec};
use monitor_media::rtsp_client::{extra_data_to_annexb, length_prefixed_to_annexb};
use monitor_media::{test_rtsp_connection, HikSupervisor};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn test_rtsp_options_probe_mock() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 512];
        let n = sock.read(&mut buf).await.unwrap();
        let req = String::from_utf8_lossy(&buf[..n]);
        assert!(req.starts_with("OPTIONS rtsp://"));
        sock.write_all(b"RTSP/1.0 200 OK\r\nCSeq: 1\r\nPublic: OPTIONS, DESCRIBE, SETUP, PLAY\r\n\r\n")
            .await
            .unwrap();
    });

    let url = format!("rtsp://admin:1234@127.0.0.1:{port}/Streaming/Channels/102");
    let res = test_rtsp_connection(&url).await;
    assert!(res.ok, "{}", res.message);
    assert!(res.message.contains("RTSP/1.0 200 OK"));
}

#[test]
fn test_annexb_helpers() {
    let lp = [0, 0, 0, 3, 0x67, 0x42, 0x00, 0, 0, 0, 2, 0x68, 0xCE];
    let annexb = length_prefixed_to_annexb(&lp);
    assert_eq!(annexb, [0, 0, 0, 1, 0x67, 0x42, 0x00, 0, 0, 0, 1, 0x68, 0xCE]);

    let avcc = [
        1, 0x42, 0x00, 0x1E, 0xFF, 0xE1, 0x00, 0x02, 0x67, 0x42, 0x01, 0x00, 0x02, 0x68, 0xCE,
    ];
    let params = extra_data_to_annexb(&avcc, false);
    assert_eq!(params, [0, 0, 0, 1, 0x67, 0x42, 0x00, 0, 0, 1, 0x68, 0xCE]);
}

#[test]
fn test_mf_h264_decoder_init() {
    let dec = MfVideoDecoder::new(VideoCodec::H264)
        .expect("Windows Media Foundation H.264 decoder deve inicializar");
    drop(dec);
}

#[tokio::test]
async fn test_hik_supervisor_lifecycle_if_daemon_built() {
    if monitor_media::find_hik_daemon_path().is_none() {
        return;
    }
    let sup = HikSupervisor::new();
    assert!(
        sup.wait_ready(Duration::from_secs(10)).await,
        "HikSupervisor deve conectar ao monitor-pdv-hik.exe"
    );
    let pid = sup.child_pid();
    assert!(pid > 0);

    // Invalid IP should return clean structured error without crashing the daemon
    let bad_dvr = DvrConfig {
        id: "bad".to_string(),
        name: "Bad DVR".to_string(),
        ip: "".to_string(),
        port: 8000,
        preset: DvrPreset::HikvisionSdk,
        ..Default::default()
    };
    let res = sup.test_dvr(&bad_dvr, 2000).await;
    assert!(!res.ok);
    assert!(sup.is_connected(), "Daemon deve permanecer vivo após erro de validação");

    sup.shutdown();
    assert!(!sup.is_connected());
}
