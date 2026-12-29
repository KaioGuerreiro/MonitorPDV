use std::path::Path;

use monitor_core::*;

fn make_test_pdvs(count: usize, tv_count: usize) -> Vec<PdvConfig> {
    let per_tv = count.div_ceil(tv_count.max(1));
    (0..count)
        .map(|i| {
            let num = format!("{:02}", i + 1);
            PdvConfig {
                id: format!("test-pdv-{num}"),
                store: String::new(),
                name: format!("PDV {num}"),
                tv_index: TvAssignment::Index((i / per_tv).min(tv_count - 1)),
                order: i as i64,
                enabled: true,
                vnc_host: format!("192.168.1.{}", 101 + i),
                vnc_port: 5900,
                vnc_password: String::new(),
                camera_mode: CameraMode::None,
                dvr_id: String::new(),
                dvr_channel: 1,
                rtsp_sub_url: String::new(),
                rtsp_main_url: String::new(),
            }
        })
        .collect()
}

#[test]
fn test_config_store_rtsp_and_csv() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = ConfigStore::new(tmp.path());
    let mut initial = store.load().unwrap();

    assert_eq!(initial.general.tv_count, 3);
    assert_eq!(initial.general.pdvs_per_tv, 6);
    assert_eq!(initial.general.camera_fit, CameraFit::Fill);
    assert!(!initial.general.vnc_fill);
    assert!(!initial.general.auto_hide_bar);
    assert!(initial.general.keep_streams_alive);

    initial.general.camera_fit = CameraFit::Cover;
    initial.general.vnc_fill = true;
    initial.general.auto_hide_bar = true;
    initial.general.keep_streams_alive = false;
    let saved = store.save(initial.clone()).unwrap();
    assert_eq!(saved.general.camera_fit, CameraFit::Cover);
    assert!(saved.general.vnc_fill);
    assert!(saved.general.auto_hide_bar);
    assert!(!saved.general.keep_streams_alive);

    let dvr_hik = DvrConfig {
        id: "dvr-1".to_string(),
        name: "DVR Hik".to_string(),
        ip: "192.168.10.200".to_string(),
        port: 554,
        sdk_port: None,
        serial_no: String::new(),
        user: "admin".to_string(),
        pass: "S@nha#:%!".to_string(),
        preset: DvrPreset::Hikvision,
        custom_sub_template: String::new(),
        custom_main_template: String::new(),
    };
    let pdv1 = PdvConfig {
        id: "pdv-1".to_string(),
        store: String::new(),
        name: "PDV 01".to_string(),
        tv_index: TvAssignment::Index(0),
        order: 0,
        enabled: true,
        vnc_host: "192.168.10.101".to_string(),
        vnc_port: 5900,
        vnc_password: "123".to_string(),
        camera_mode: CameraMode::Dvr,
        dvr_id: "dvr-1".to_string(),
        dvr_channel: 1,
        rtsp_sub_url: String::new(),
        rtsp_main_url: String::new(),
    };
    let mut pdv12 = pdv1.clone();
    pdv12.id = "pdv-12".to_string();
    pdv12.name = "PDV 12".to_string();
    pdv12.dvr_channel = 12;

    let urls1 = build_rtsp_urls(&pdv1, std::slice::from_ref(&dvr_hik));
    assert_eq!(
        urls1.sub_url,
        "rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/102"
    );
    assert_eq!(
        urls1.main_url,
        "rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/101"
    );

    let urls12 = build_rtsp_urls(&pdv12, std::slice::from_ref(&dvr_hik));
    assert_eq!(
        urls12.sub_url,
        "rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/1202"
    );
    assert_eq!(
        urls12.main_url,
        "rtsp://admin:S%40nha%23%3A%25!@192.168.10.200:554/Streaming/Channels/1201"
    );

    let mut dvr_intel = dvr_hik.clone();
    dvr_intel.id = "dvr-2".to_string();
    dvr_intel.name = "DVR Intelbras".to_string();
    dvr_intel.preset = DvrPreset::Intelbras;
    dvr_intel.pass = "abc".to_string();
    let mut pdv_intel = pdv1.clone();
    pdv_intel.dvr_id = "dvr-2".to_string();
    pdv_intel.dvr_channel = 4;
    let urls_intel = build_rtsp_urls(&pdv_intel, &[dvr_intel]);
    assert_eq!(
        urls_intel.sub_url,
        "rtsp://admin:abc@192.168.10.200:554/cam/realmonitor?channel=4&subtype=1"
    );
    assert_eq!(
        urls_intel.main_url,
        "rtsp://admin:abc@192.168.10.200:554/cam/realmonitor?channel=4&subtype=0"
    );

    // Atomic save + backup
    initial.dvrs = vec![dvr_hik.clone()];
    initial.pdvs = vec![pdv1.clone(), pdv12.clone()];
    store.save(initial.clone()).unwrap();
    store.save(initial).unwrap();
    assert!(store.config_path().exists());
    assert!(store.backup_path().exists());

    // CSV round-trip
    let csv = export_pdvs_to_csv(&[pdv1, pdv12], std::slice::from_ref(&dvr_hik));
    let reimported = import_pdvs_from_csv(&csv, &[dvr_hik]);
    assert_eq!(reimported.len(), 2);
    assert_eq!(reimported[0].name, "PDV 01");
    assert_eq!(reimported[0].dvr_id, "dvr-1");
    assert_eq!(reimported[1].dvr_channel, 12);

    // iVMS-4200 CSV import + merge + hikvision-sdk command URL
    let ivms_csv = [
        "Device Type,Name,IP Address,Port No.,Serial No.,User Name,Device Password,TLS",
        "Encoding Device,Loja Teste,203.0.113.10,8000,iDS-7232HQHI-M2/XT,demo_user,Demo@12345,0",
        "Encoding Device,Filial 2,198.51.100.20,8001,DS-7104HGHI-F1,admin,secret123,0",
    ]
    .join("\r\n");
    let ivms_dvrs = import_dvrs_from_ivms_csv(&ivms_csv).unwrap();
    assert_eq!(ivms_dvrs.len(), 2);
    assert_eq!(ivms_dvrs[0].name, "Loja Teste");
    assert_eq!(ivms_dvrs[0].ip, "203.0.113.10");
    assert_eq!(ivms_dvrs[0].port, 8000);
    assert_eq!(ivms_dvrs[0].sdk_port, Some(8000));
    assert_eq!(ivms_dvrs[0].pass, "Demo@12345");
    assert_eq!(ivms_dvrs[0].preset, DvrPreset::HikvisionSdk);

    let sdk_pdv = PdvConfig {
        camera_mode: CameraMode::Dvr,
        dvr_id: ivms_dvrs[0].id.clone(),
        dvr_channel: 5,
        ..Default::default()
    };
    let sdk_urls = build_rtsp_urls(&sdk_pdv, &ivms_dvrs);
    assert!(sdk_urls.sub_url.starts_with("exec:./hikbridge.exe --stream "));
    assert!(sdk_urls.sub_url.includes_str("--port 8000"));
    assert!(sdk_urls.sub_url.includes_str("--channel 5 --subtype 1"));
    assert!(!sdk_urls.sub_url.includes_str("Demo@12345"));
    assert!(sdk_urls.main_url.includes_str("--channel 5 --subtype 0"));

    let mut existing_custom = ivms_dvrs[0].clone();
    existing_custom.id = "keep-id-1".to_string();
    existing_custom.port = 1554;
    let merged = merge_imported_dvrs(&[existing_custom], &ivms_dvrs);
    assert_eq!(merged.updated, 1);
    assert_eq!(merged.added, 1);
    assert_eq!(merged.dvrs.len(), 2);
    assert_eq!(merged.dvrs[0].id, "keep-id-1");
    assert_eq!(merged.dvrs[0].port, 1554);

    let mut legacy = ivms_dvrs[0].clone();
    legacy.id = "keep-id-2".to_string();
    legacy.preset = DvrPreset::Hikvision;
    legacy.port = 554;
    let migrated = merge_imported_dvrs(&[legacy], &ivms_dvrs);
    assert_eq!(migrated.dvrs[0].id, "keep-id-2");
    assert_eq!(migrated.dvrs[0].preset, DvrPreset::HikvisionSdk);
    assert_eq!(migrated.dvrs[0].port, 8000);
}

trait StrExt {
    fn includes_str(&self, pat: &str) -> bool;
}
impl StrExt for String {
    fn includes_str(&self, pat: &str) -> bool {
        self.contains(pat)
    }
}

#[test]
fn test_rotation_engine_per_tv_and_global() {
    let demo_pdvs = make_test_pdvs(24, 3);

    let mut engine = RotationEngine::new();
    let cfg_per_tv = AppConfig {
        version: 1,
        general: GeneralConfig {
            tv_count: 3,
            pdvs_per_tv: 6,
            rotation_seconds: 10,
            rotation_mode: RotationMode::PerTv,
            ..Default::default()
        },
        tvs: vec![
            TvConfig::new_default(0),
            TvConfig::new_default(1),
            TvConfig::new_default(2),
        ],
        stores: Vec::new(),
        dvrs: Vec::new(),
        pdvs: demo_pdvs.clone(),
    };
    engine.configure(&cfg_per_tv);

    for tv in 0..3 {
        let st = engine.get_tv_state(tv).unwrap();
        assert_eq!(st.page_index, 0);
        assert_eq!(st.total_pages, 2);
        assert_eq!(st.pdvs.len(), 6);
        assert_eq!(st.next_page_pdvs.len(), 2);
        assert_eq!(st.active_pdv_ids.len(), 8);
        assert!(st.keep_streams_alive);
        assert!(st.config_revision >= 1);
        let key = st.connection_keys.get(&st.pdvs[0].id).unwrap();
        assert_eq!(key.len(), 16);
    }

    engine.set_paused(0, true);
    let mut events = Vec::new();
    for _ in 0..10 {
        events.extend(engine.tick());
    }

    assert_eq!(engine.get_tv_state(0).unwrap().page_index, 0);
    assert_eq!(engine.get_tv_state(0).unwrap().pdvs.len(), 6);
    assert_eq!(engine.get_tv_state(1).unwrap().page_index, 1);
    assert_eq!(engine.get_tv_state(1).unwrap().pdvs.len(), 2);
    assert_eq!(engine.get_tv_state(1).unwrap().next_page_pdvs.len(), 6);
    assert_eq!(engine.get_tv_state(2).unwrap().page_index, 1);
    assert_eq!(engine.get_tv_state(2).unwrap().pdvs.len(), 2);

    let tv1_ticks: Vec<_> = events.iter().filter(|e| e.tv_index == 1).collect();
    assert_eq!(tv1_ticks.iter().filter(|e| e.page_changed).count(), 1);
    assert_eq!(tv1_ticks.iter().filter(|e| !e.page_changed).count(), 9);

    // Mode 2: global pool
    let mut global_engine = RotationEngine::new();
    let cfg_global = AppConfig {
        version: 1,
        general: GeneralConfig {
            tv_count: 3,
            pdvs_per_tv: 6,
            rotation_seconds: 5,
            rotation_mode: RotationMode::Global,
            ..Default::default()
        },
        tvs: vec![
            TvConfig::new_default(0),
            TvConfig::new_default(1),
            TvConfig::new_default(2),
        ],
        stores: Vec::new(),
        dvrs: Vec::new(),
        pdvs: demo_pdvs,
    };
    global_engine.configure(&cfg_global);

    assert_eq!(global_engine.get_tv_state(0).unwrap().pdvs[0].name, "PDV 01");
    assert_eq!(global_engine.get_tv_state(0).unwrap().pdvs[5].name, "PDV 06");
    assert_eq!(global_engine.get_tv_state(1).unwrap().pdvs[0].name, "PDV 07");
    assert_eq!(global_engine.get_tv_state(2).unwrap().pdvs[5].name, "PDV 18");

    for _ in 0..5 {
        global_engine.tick();
    }
    assert_eq!(global_engine.get_tv_state(0).unwrap().page_index, 1);
    assert_eq!(global_engine.get_tv_state(0).unwrap().pdvs.len(), 6);
    assert_eq!(global_engine.get_tv_state(0).unwrap().pdvs[0].name, "PDV 19");
    assert_eq!(global_engine.get_tv_state(1).unwrap().pdvs.len(), 0);
    assert_eq!(global_engine.get_tv_state(2).unwrap().pdvs.len(), 0);

    for _ in 0..5 {
        global_engine.tick();
    }
    assert_eq!(global_engine.get_tv_state(0).unwrap().page_index, 0);
    assert_eq!(global_engine.get_tv_state(0).unwrap().pdvs[0].name, "PDV 01");
}

#[test]
fn test_real_appdata_config_readonly_if_present() {
    let dir = default_config_dir();
    let cfg_path = dir.join("config.json");
    if !Path::new(&cfg_path).exists() {
        return;
    }
    let loaded = ConfigStore::load_readonly(&cfg_path)
        .expect("Deve carregar %APPDATA%\\monitor-pdv\\config.json sem erros");
    println!(
        "Config real validada (read-only): {} TV(s), {} DVR(s), {} PDV(s)",
        loaded.general.tv_count,
        loaded.dvrs.len(),
        loaded.pdvs.len()
    );
    assert!(loaded.general.tv_count >= 1);
}

#[test]
fn test_hik_proto_roundtrip() {
    let cmd = HikCommand::Subscribe {
        stream_id: 42,
        ip: "127.0.0.1".to_string(),
        port: 8000,
        user: "admin".to_string(),
        pass: "secret".to_string(),
        channel: 5,
        subtype: 1,
        paused: false,
        max_fps: 10,
        max_width: 0,
        secret_key: String::new(),
    };
    let mut buf = Vec::new();
    write_control_sync(&mut buf, &cmd).unwrap();
    let yv12 = vec![128u8; 64 * 64 * 3 / 2];
    write_yv12_sync(&mut buf, 42, 64, 64, 7, &yv12).unwrap();

    let mut cursor = std::io::Cursor::new(buf);
    match read_frame_sync(&mut cursor).unwrap() {
        IpcFrame::Control(raw) => {
            let decoded: HikCommand = serde_json::from_slice(&raw).unwrap();
            assert_eq!(decoded, cmd);
        }
        _ => panic!("expected control frame"),
    }
    match read_frame_sync(&mut cursor).unwrap() {
        IpcFrame::Yv12(pkt) => {
            assert_eq!(pkt.stream_id, 42);
            assert_eq!(pkt.width, 64);
            assert_eq!(pkt.height, 64);
            assert_eq!(pkt.seq, 7);
            assert_eq!(pkt.data, yv12);
        }
        _ => panic!("expected yv12 frame"),
    }
}

#[test]
fn test_resolution_and_fps_defaults_and_clamping() {
    let mut cfg = AppConfig::default();
    assert_eq!(cfg.general.camera_resolution, CameraResolution::SubStream);
    assert_eq!(cfg.general.camera_fps, 10);
    assert_eq!(cfg.general.vnc_resolution, VncResolution::Medium);
    assert_eq!(cfg.general.vnc_fps, 10);
    cfg.general.camera_fps = 99;
    cfg.general.vnc_fps = 0;
    let norm = normalize_config(cfg);
    assert_eq!(norm.general.camera_fps, 30);
    assert_eq!(norm.general.vnc_fps, 1);
}

#[test]
fn test_store_grouping_and_normalization() {
    let dvr = DvrConfig {
        id: "dvr-loja02".to_string(),
        name: "LOJA 02".to_string(),
        ..Default::default()
    };
    let explicit_pdv = PdvConfig {
        store: "LOJA 02".to_string(),
        name: "Caixa Central".to_string(),
        camera_mode: CameraMode::None,
        ..Default::default()
    };
    let legacy_pdv = PdvConfig {
        store: String::new(),
        name: "PDV 11".to_string(),
        camera_mode: CameraMode::Dvr,
        dvr_id: "dvr-loja02".to_string(),
        ..Default::default()
    };

    let (k1, l1, _) = get_pdv_store_info(&explicit_pdv, std::slice::from_ref(&dvr));
    let (k2, l2, _) = get_pdv_store_info(&legacy_pdv, std::slice::from_ref(&dvr));
    assert_eq!(k1, store_group_key("LOJA 02"));
    assert_eq!(k1, k2);
    assert_eq!(l1, "LOJA 02");
    assert_eq!(l2, "LOJA 02");

    let mut cfg = AppConfig::default();
    cfg.stores = vec![
        StoreConfig {
            id: String::new(),
            name: " loja 02 ".to_string(),
            default_dvr_id: "dvr-loja02".to_string(),
        },
        StoreConfig {
            id: "dup".to_string(),
            name: "LOJA 02".to_string(),
            default_dvr_id: String::new(),
        },
    ];
    let norm = normalize_config(cfg);
    assert_eq!(norm.stores.len(), 1);
    assert_eq!(norm.stores[0].name, "loja 02");
    assert_eq!(norm.stores[0].default_dvr_id, "dvr-loja02");
    assert!(!norm.stores[0].id.is_empty());
}
