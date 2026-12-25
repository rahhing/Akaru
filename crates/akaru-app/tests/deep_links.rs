use akaru_app::{
    AutoDownloaderTab, CatalogKind, CatalogPlayTarget, DeepLink, DownloadsTab, ImdbId, LiveChannel,
    LiveLink, LiveStartPosition, PlayLink, PlayMode, PlayTarget, Profile, ProfileId, Route,
    RouteError, ServerId, ServerItemId, Timestamp, link::InviteText, link_profile_ref,
    resolve_link_profile,
};

const INVITE: &str = "akaru-link:1:eyJpZCI6WzEsMSwxLDEsMSwxLDEsMSwxLDEsMSwxLDEsMSwxLDFdLCJhZGRyZXNzIjp7ImlkIjoiZWE0YTZjNjNlMjljNTIwYWJlZjU1MDdiMTMyZWM1Zjk5NTQ3NzZhZWJlYmU3YjkyNDIxZWVhNjkxNDQ2ZDIyYyIsImFkZHJzIjpbXX0sInFyIjpbMiwyLDIsMiwyLDIsMiwyLDIsMiwyLDIsMiwyLDIsMl19";

fn item(server: &str, id: &str) -> PlayTarget {
    PlayTarget::Item {
        server: ServerId::new(server),
        item: ServerItemId::new(id),
    }
}

#[test]
fn parses_server_items_and_launcher_ids() {
    let link = DeepLink::parse("akaru://play?server=abc123&id=42&mode=shuffle&profile=Kids");
    let shelf =
        DeepLink::parse("akaru://play?content_id=akaru_abc123_42&server=ignored&id=ignored");
    let shelf_underscores = DeepLink::parse("akaru://play?content_id=akaru_abc123_item_part_2");

    assert_eq!(
        link,
        Ok(DeepLink::Play(PlayLink {
            target: item("abc123", "42"),
            mode: PlayMode::Shuffle,
            profile: Some("Kids".into()),
        }))
    );
    assert_eq!(
        shelf,
        Ok(DeepLink::Play(PlayLink {
            target: item("abc123", "42"),
            mode: PlayMode::Next,
            profile: None,
        }))
    );
    assert!(
        matches!(shelf_underscores, Ok(DeepLink::Play(PlayLink { target, .. })) if target == item("abc123", "item_part_2"))
    );
}

#[test]
fn normalizes_catalog_ids_within_the_original_integer_range() {
    let link = DeepLink::parse(
        "akaru://play?type=Show&tvdb=81189&imdb=TT0903747&plex=5d9c086c46115600200aa2fe",
    )
    .unwrap();
    let DeepLink::Play(PlayLink {
        target: PlayTarget::Catalog(target),
        ..
    }) = link
    else {
        panic!("expected catalog play link");
    };
    let max = DeepLink::parse("akaru://play?type=movie&tmdb=9223372036854775807").unwrap();

    assert_eq!(
        target,
        CatalogPlayTarget {
            kind: CatalogKind::Show,
            tmdb: None,
            tvdb: Some(81_189),
            imdb: Some(ImdbId::new("tt0903747")),
            plex_hash: Some("5d9c086c46115600200aa2fe".into()),
        }
    );
    assert_eq!(
        target.plex_guid().as_deref(),
        Some("plex://show/5d9c086c46115600200aa2fe")
    );
    assert_eq!(
        max.to_uri(),
        "akaru://play?type=movie&tmdb=9223372036854775807"
    );
}

#[test]
fn parses_live_start_positions_and_aliases() {
    let link = DeepLink::parse("akaru://live?channel=4.1&server=abc123&start=beginning");

    assert_eq!(
        link,
        Ok(DeepLink::Live(LiveLink {
            channel: "4.1".into(),
            server: Some(ServerId::new("abc123")),
            start: LiveStartPosition::Beginning,
            profile: None,
        }))
    );

    for (query, expected) in [
        ("", LiveStartPosition::Ask),
        ("&start=live", LiveStartPosition::Live),
        ("&start=NOW", LiveStartPosition::Live),
        ("&start=Start", LiveStartPosition::Beginning),
    ] {
        let link = DeepLink::parse(&format!("akaru://live?channel=KNTV{query}"));

        assert!(matches!(link, Ok(DeepLink::Live(LiveLink { start, .. })) if start == expected));
    }
}

#[test]
fn parses_open_and_keeps_external_player_callback_whole() {
    let external =
        "akaru://external-player/success/s1?position=12.5&duration=1420.016&profile=Ignored";

    assert_eq!(
        DeepLink::parse("akaru://open"),
        Ok(DeepLink::Open { profile: None })
    );
    assert_eq!(
        DeepLink::parse("AKARU://OPEN"),
        Ok(DeepLink::Open { profile: None })
    );
    assert_eq!(
        DeepLink::parse(" akaru://%6Fpen?profile=%20Kids%20 "),
        Ok(DeepLink::Open {
            profile: Some("Kids".into())
        })
    );

    for uri in [
        "akaru://open:70000",
        "akaru://open:-2",
        "akaru://open:0x50",
        r"akaru:\\open",
        r"akaru://open\path",
    ] {
        assert_eq!(
            DeepLink::parse(uri),
            Ok(DeepLink::Open { profile: None }),
            "{uri}"
        );
    }

    assert!(DeepLink::parse("akaru://foo@bar@open").is_err());
    assert!(DeepLink::parse("akaru://open:abc").is_err());

    let link = DeepLink::parse(external).unwrap();

    assert_eq!(link.profile(), None);
    assert_eq!(link.to_uri(), external);
}

#[test]
fn parses_the_queue_of_downloads() {
    let link = DeepLink::parse("akaru://downloads").unwrap();

    assert_eq!(link.to_uri(), "akaru://downloads");
    assert_eq!(
        Route::from(link),
        Route::Downloads {
            tab: DownloadsTab::Queue
        }
    );
}

#[test]
fn parses_the_auto_downloader_and_an_invite() {
    let invite = InviteText::parse(INVITE).unwrap();

    assert_eq!(
        DeepLink::parse("akaru://auto-downloader"),
        Ok(DeepLink::AutoDownloader {
            tab: AutoDownloaderTab::Rules
        })
    );
    assert_eq!(
        DeepLink::parse("akaru://auto-downloader?tab=queue"),
        Ok(DeepLink::AutoDownloader {
            tab: AutoDownloaderTab::Queue
        })
    );
    assert_eq!(
        DeepLink::parse(&format!("akaru://link?invite={INVITE}")),
        Ok(DeepLink::Invite(invite.clone()))
    );

    let link = DeepLink::Invite(invite);

    assert_eq!(DeepLink::parse(&link.to_uri()), Ok(link));
}

#[test]
fn refuses_a_link_that_is_too_long() {
    let link = format!("akaru://open?profile={}", "a".repeat(DeepLink::MAX_LENGTH));

    assert_eq!(DeepLink::parse(&link), Err(RouteError::TooLong));
}

#[test]
fn rejects_incomplete_and_malformed_links() {
    for invalid in [
        "https://example.com/play?server=a&id=1",
        "akaru://unknown",
        "akaru://play",
        "akaru://play?id=42",
        "akaru://play?server=abc123",
        "akaru://play?server=abc123&id=42&mode=random",
        "akaru://play?content_id=garbage",
        "akaru://play?content_id=akaru__42",
        "akaru://play?type=movie",
        "akaru://play?type=episode&tmdb=1",
        "akaru://play?type=movie&tmdb=12a",
        "akaru://play?type=movie&tmdb=99999999999999999999999",
        "akaru://play?type=movie&tvdb=9223372036854775808",
        "akaru://play?type=movie&imdb=0903747",
        "akaru://play?type=movie&plex=not-a-hash",
        "akaru://live",
        "akaru://live?channel=",
        "akaru://live?channel=4&start=sideways",
        "akaru://play?server=a&id=%E0%A4%A",
        "akaru://auto-downloader?tab=unknown",
        "akaru://link",
        "akaru://link?invite=",
        "akaru://link?invite=12345678",
        "akaru://link?invite=akaru-link:1:e30",
    ] {
        assert!(DeepLink::parse(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn round_trips_links_and_preserves_query_precedence() {
    for uri in [
        "akaru://open",
        "akaru://open?profile=Kids",
        "akaru://play?server=srv+1&id=a%2Fb%26c",
        "akaru://play?type=movie&tmdb=603&imdb=tt0133093&profile=plex-home-1",
        "akaru://play?type=show&plex=5d9c086c46115600200aa2fe&mode=shuffle",
        "akaru://live?channel=KNTV+%26+co&server=abc&start=live",
        "akaru://open?profile=~%2A",
        "akaru://auto-downloader?tab=settings",
    ] {
        let link = DeepLink::parse(uri).unwrap();

        assert_eq!(link.to_uri(), uri);
        assert_eq!(DeepLink::parse(&link.to_uri()), Ok(link));
    }

    let link =
        DeepLink::parse("akaru://play?server=old&server=new&id=42&mode=&type=movie&tmdb=603");

    assert!(
        matches!(link, Ok(DeepLink::Play(PlayLink { mode: PlayMode::Next, target, .. })) if target == item("new", "42"))
    );
}

#[test]
fn matches_channels_by_priority_and_rejects_ambiguous_numbers() {
    let channels = [
        LiveChannel {
            key: "k1".into(),
            identifier: Some("004.1".into()),
            number: Some("4.1".into()),
            call_sign: Some("KNTVDT".into()),
        },
        LiveChannel {
            key: "k2".into(),
            identifier: Some("011.1".into()),
            number: Some("11.1".into()),
            call_sign: Some("KNTVDT2".into()),
        },
        LiveChannel {
            key: "k3".into(),
            identifier: Some("036.1".into()),
            number: Some("4.1".into()),
            call_sign: Some("KICU".into()),
        },
    ];
    let select = |name: &str| {
        LiveLink {
            channel: name.into(),
            server: None,
            start: LiveStartPosition::Ask,
            profile: None,
        }
        .select_channel(&channels)
        .map(|channel| channel.key.as_str())
    };

    assert_eq!(select("k2"), Some("k2"));
    assert_eq!(select("036.1"), Some("k3"));
    assert_eq!(select("11.1"), Some("k2"));
    assert_eq!(select("kntvdt"), Some("k1"));
    assert_eq!(select("4.1"), None);
    assert_eq!(select("999"), None);
}

#[test]
fn matches_profile_id_then_home_uuid_then_display_name() {
    let profile = |id: &str, display_name: &str, uuid: Option<&str>| Profile {
        id: ProfileId::new(id),
        display_name: display_name.into(),
        plex_home_user_uuid: uuid.map(str::to_owned),
        created_at: Timestamp::default(),
        pin_required: false,
        avatar: None,
        last_used_at: None,
        set_up: false,
    };
    let profiles = [
        profile("plex-home-1", "Main", Some("AAAA1111")),
        profile("local-1", "Kids", None),
        profile("plex-home-2", "Guest", Some("BBBB2222")),
        profile("local-2", "local-1", None),
    ];

    let ambiguous = [profiles[1].clone(), profile("local-3", "KIDS", None)];

    assert_eq!(
        resolve_link_profile(&profiles, "local-1"),
        Some(&profiles[1])
    );
    assert_eq!(
        resolve_link_profile(&profiles, "bbbb2222"),
        Some(&profiles[2])
    );
    assert_eq!(
        resolve_link_profile(&profiles, " kids "),
        Some(&profiles[1])
    );
    assert_eq!(resolve_link_profile(&profiles, "Nobody"), None);
    assert_eq!(resolve_link_profile(&ambiguous, "kids"), None);

    for profile in &profiles {
        assert_eq!(
            resolve_link_profile(&profiles, link_profile_ref(profile)),
            Some(profile)
        );
    }
}
