use akaru_export::{
    BridgeData, Bundle, ImportError, PreferenceValue, Section, Setting, download_tag, import,
    read_imported,
};
use akaru_store::Store;

const CURRENT: &[u8] = include_bytes!("fixtures/satra2-v25.json");
const LEGACY: &[u8] = include_bytes!("fixtures/satra2-v14.json");

#[test]
fn imports_each_portable_section_and_replays_idempotently() {
    let store = Store::in_memory().unwrap();
    let bundle = Bundle::from_json(CURRENT).unwrap();

    let report = import(&store, &bundle).unwrap();

    assert_eq!(report.source_schema, 25);
    assert_eq!(report.sections.len(), 14);
    assert!(
        report
            .sections
            .values()
            .all(|count| count.imported > 0 && count.unchanged == 0)
    );
    assert_eq!(report.count(Section::Profiles).imported, 2);
    assert_eq!(report.count(Section::Settings).imported, 5);
    assert_eq!(report.count(Section::Downloads).imported, 1);

    let stored = read_imported(&store).unwrap();

    assert_eq!(stored.downloads, bundle.data.downloads);
    assert_eq!(
        stored.tracker_write_queues,
        bundle.data.tracker_write_queues
    );
    assert_eq!(stored.theme, bundle.data.theme);
    assert_eq!(stored.sync_rule_downloads, bundle.data.sync_rule_downloads);
    assert_eq!(
        stored.offline_progress_queue,
        bundle.data.offline_progress_queue
    );
    assert_eq!(
        stored.downloads[0].md5_tag.as_deref(),
        Some(download_tag("server-fixture:80").as_str())
    );
    assert_eq!(stored.downloads[0].additional_part_paths[1], None);

    let repeat = import(&store, &bundle).unwrap();

    assert!(
        repeat
            .sections
            .values()
            .all(|count| count.imported == 0 && count.unchanged > 0)
    );
}

#[test]
fn imports_older_rows_without_optional_drift_columns() {
    let store = Store::in_memory().unwrap();
    let bundle = Bundle::from_json(LEGACY).unwrap();

    assert_eq!(import(&store, &bundle).unwrap().source_schema, 14);

    let stored = read_imported(&store).unwrap();

    assert!(stored.downloads[0].additional_part_paths.is_empty());
    assert_eq!(stored.downloads[0].library_id, None);
    assert_eq!(stored.offline_progress_queue[0].profile_id, None);
}

#[test]
fn duplicate_at_end_rolls_back_earlier_writes() {
    let store = Store::in_memory().unwrap();
    let mut bundle = Bundle::from_json(CURRENT).unwrap();

    bundle
        .data
        .download_owners
        .push(bundle.data.download_owners[0].clone());

    assert!(matches!(
        import(&store, &bundle),
        Err(ImportError::Duplicate {
            section: Section::DownloadOwners
        })
    ));
    assert_eq!(read_imported(&store).unwrap(), BridgeData::default());
}

#[test]
fn conflicting_reimport_leaves_previous_records_intact() {
    let store = Store::in_memory().unwrap();
    let mut bundle = Bundle::from_json(CURRENT).unwrap();

    import(&store, &bundle).unwrap();

    let original = read_imported(&store).unwrap();

    bundle.data.downloads[0].video_file_path = Some("/tmp/changed.mp4".into());
    bundle
        .data
        .local_play_history
        .push(akaru_export::PlayHistory {
            global_key: "extra:1".into(),
            played_at: 4,
        });

    assert!(matches!(
        import(&store, &bundle),
        Err(ImportError::Conflict {
            section: Section::Downloads
        })
    ));
    assert_eq!(read_imported(&store).unwrap(), original);
}

#[test]
fn rejects_disallowed_setting_keys_and_wrong_types() {
    let store = Store::in_memory().unwrap();
    let mut bundle = Bundle::from_json(CURRENT).unwrap();

    for (key, value) in [
        ("access_token", PreferenceValue::String("sample".into())),
        (
            "custom_download_path",
            PreferenceValue::String("/tmp".into()),
        ),
        ("enable_hdr", PreferenceValue::Int(1)),
        ("enable_unknown_scrobble", PreferenceValue::Bool(true)),
    ] {
        bundle.data.settings.push(Setting {
            profile_id: None,
            key: key.into(),
            value,
        });

        assert!(
            matches!(import(&store, &bundle), Err(ImportError::Setting { key: rejected }) if rejected == key)
        );

        bundle.data.settings.pop();
    }
}

#[test]
fn rejects_connection_tokens_and_credential_bearing_urls() {
    let mut value: serde_json::Value = serde_json::from_slice(CURRENT).unwrap();

    value["data"]["connections"][1]["config"]["accessToken"] = "fixture-secret".into();

    assert!(matches!(
        Bundle::from_json(&serde_json::to_vec(&value).unwrap()),
        Err(ImportError::Decode(_))
    ));

    value["data"]["connections"][1]["config"]
        .as_object_mut()
        .unwrap()
        .remove("accessToken");
    value["data"]["connections"][1]["config"]["baseUrl"] =
        "https://media.example.test?api_key=fixture-secret".into();

    let bundle = Bundle::from_json(&serde_json::to_vec(&value).unwrap()).unwrap();

    assert!(matches!(
        import(&Store::in_memory().unwrap(), &bundle),
        Err(ImportError::Url {
            section: Section::Connections,
            ..
        })
    ));
}

#[test]
fn reports_unsupported_format_before_decoding_its_shape() {
    assert!(matches!(
        Bundle::from_json(br#"{"formatVersion":2,"versionTwoPayload":"different shape"}"#),
        Err(ImportError::Version(2))
    ));
}
