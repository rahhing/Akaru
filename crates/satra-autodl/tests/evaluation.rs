use satra_autodl::{
    Airing, Condition, ConditionMode, Destination, EpisodeSelection, EvaluationContext, Failure,
    Filters, MatchHint, MatchedEpisodes, ProfileCondition, QueueItem, QueueState, Release,
    Repository, Rule, ScoringProfile, Target, Ticket, TitleComparison, Transition, evaluate,
    file_episode, parse_feed, poll_at, title_matches,
};
use satra_ext_seanime::types::AnimeTorrent;
use satra_store::Store;
use satra_types::{AniListId, EpisodeRef, ProfileId, Timestamp, TitleKey};

const FEED: &[u8] = include_bytes!("fixtures/releases.xml");
const PROVIDER: &str = include_str!("fixtures/provider.json");

fn rule() -> Rule {
    Rule {
        id: 8,
        title: TitleKey::AniList(AniListId::new(900)),
        name: "Glass Harbor".to_owned(),
        cover: None,
        aliases: Vec::new(),
        comparison: TitleComparison::Likely,
        episodes: EpisodeSelection::Exact(3),
        offset: -24,
        filters: Filters::default(),
        providers: Vec::new(),
        profile: None,
        enabled: true,
    }
}

fn provider_releases() -> Vec<Release> {
    let releases: Vec<AnimeTorrent> = serde_json::from_str(PROVIDER).unwrap();

    releases
        .iter()
        .map(|torrent| Release::from_provider("sample", torrent))
        .collect()
}

#[test]
fn filters_rss_metadata_and_provider_names() {
    let feed = parse_feed("rss:4", "https://feed.invalid/", FEED).unwrap();
    let mut releases: Vec<_> = feed.into_iter().map(|item| item.release).collect();
    let mut rule = rule();

    releases.extend(provider_releases());
    rule.providers = vec!["rss:4".into()];
    rule.filters = Filters {
        groups: vec!["north".into()],
        resolutions: vec![1080],
        terms: vec!["AAC".into()],
        excluded_terms: vec!["dub".into()],
        min_seeders: Some(40),
        min_bytes: Some(1024 * 1024 * 1024),
        max_bytes: Some(2 * 1024 * 1024 * 1024),
    };

    let result = evaluate(&rule, None, &releases, EvaluationContext::default());
    let [accepted] = result.as_slice() else {
        panic!("expected one accepted release")
    };

    assert_eq!(accepted.release.provider, "rss:4");
    assert_eq!(accepted.release.seeders, Some(42));
    assert_eq!(accepted.release.bytes, Some(1_610_612_736));
    assert_eq!(
        accepted.hint.episodes,
        MatchedEpisodes::Single {
            episode: EpisodeRef::Main { number: 3 },
            release_number: Some(27)
        }
    );
    assert!(title_matches(
        "Glass Harbor",
        "The Glass Harbor",
        TitleComparison::Contains
    ));
    assert!(!title_matches(
        "Glass Harbor",
        "Glass Harbors",
        TitleComparison::Contains
    ));
}

#[test]
fn profile_scores_matches_and_rejects_missing_requirements_or_blocks() {
    let mut profile = ScoringProfile {
        id: 2,
        name: "Preferred 1080p".into(),
        conditions: vec![
            ProfileCondition {
                mode: ConditionMode::Required,
                condition: Condition::Group("North".into()),
                points: 2,
            },
            ProfileCondition {
                mode: ConditionMode::Score,
                condition: Condition::Resolution(1080),
                points: 5,
            },
            ProfileCondition {
                mode: ConditionMode::Blocking,
                condition: Condition::Term("dub".into()),
                points: 100,
            },
        ],
        minimum_score: 7,
        delay_minutes: 20,
    };
    let releases = provider_releases();
    let context = EvaluationContext {
        now: Timestamp::from_unix_millis(6_600_000),
        next_episode: Some(3),
        aired_at: Some(Timestamp::from_unix_millis(6_000_000)),
        episode_count: Some(12),
    };

    let result = evaluate(&rule(), Some(&profile), &releases, context);
    let [accepted] = result.as_slice() else {
        panic!("expected one accepted release")
    };

    assert_eq!(accepted.score, 7);
    assert_eq!(accepted.ready_at, Timestamp::from_unix_millis(7_200_000));

    profile.minimum_score = 8;

    assert!(evaluate(&rule(), Some(&profile), &releases, context).is_empty());
}

#[test]
fn corrects_offset_in_batch_files_and_rejects_unrepresentable_numbers() {
    let mut rule = rule();
    let releases = provider_releases();

    rule.episodes = EpisodeSelection::Range { first: 3, last: 4 };

    let decisions = evaluate(&rule, None, &releases, EvaluationContext::default());
    let batch = decisions
        .iter()
        .find(|decision| decision.release.batch)
        .unwrap();

    assert_eq!(
        file_episode(
            &batch.hint.episodes,
            "[North] Glass Harbor - 28 (1080p).mkv",
            false
        ),
        Some(EpisodeRef::Main { number: 4 })
    );
    assert_eq!(
        file_episode(
            &batch.hint.episodes,
            "[North] Glass Harbor - 26 (1080p).mkv",
            false
        ),
        None
    );
    assert_eq!(
        file_episode(
            &batch.hint.episodes,
            "[North] Glass Harbor - 01 (1080p).mkv",
            false
        ),
        None
    );
    assert_eq!(file_episode(&batch.hint.episodes, "Extras.mkv", true), None);
}

#[test]
fn polls_at_airing_then_uses_dense_window_and_sparse_interval() {
    let ms = Timestamp::from_unix_millis;
    let airings = [Airing {
        time: ms(7_200_000),
        episode: 3,
    }];

    assert_eq!(poll_at(ms(1_000), None, &airings), ms(1_000));
    assert_eq!(
        poll_at(ms(6_500_000), Some(ms(6_000_000)), &airings),
        ms(7_200_000)
    );
    assert_eq!(
        poll_at(ms(7_260_000), Some(ms(7_200_000)), &airings),
        ms(7_500_000)
    );
    assert_eq!(
        poll_at(ms(21_600_000), Some(ms(21_500_000)), &airings),
        ms(25_100_000)
    );
    assert_eq!(poll_at(ms(1_000), Some(ms(1_001)), &airings), ms(1_000));
}

#[test]
fn queue_transitions_persist_and_failed_jobs_keep_their_ticket() {
    let now = Timestamp::from_unix_millis(4_000);
    let store = Store::in_memory().unwrap();
    let owner = ProfileId::new("one");
    let other = ProfileId::new("two");

    let repository = Repository::new(&store, &owner);
    let mut job = QueueItem {
        id: 17,
        rule: 8,
        title: "Glass Harbor".into(),
        release: "[North] Glass Harbor - 27".into(),
        provider: "rss:4".into(),
        resolution: Some(1080),
        hint: MatchHint {
            title: rule().title,
            episodes: MatchedEpisodes::Single {
                episode: EpisodeRef::Main { number: 3 },
                release_number: Some(27),
            },
        },
        score: 7,
        seeders: Some(42),
        ready_at: now,
        added_at: Timestamp::default(),
        updated_at: Timestamp::default(),
        source_secret: "test-source".into(),
        destination: Destination {
            target: Target::BuiltIn,
            root: None,
            client_directory: String::new(),
        },
        state: QueueState::Queued,
    };
    let ticket = Ticket::Downloads(vec!["download-one".into()]);

    assert!(
        job.transition(Transition::Prepare, Timestamp::default())
            .is_err()
    );
    assert!(job.transition(Transition::Finish, now).is_err());

    repository.save_rule(&rule()).unwrap();
    job.transition(Transition::Prepare, now).unwrap();
    job.transition(Transition::Start(ticket.clone()), now)
        .unwrap();
    job.transition(Transition::Fail(Failure::Download), now)
        .unwrap();
    repository.save_item(&job).unwrap();

    assert_eq!(repository.configuration().unwrap().rules, vec![rule()]);
    assert_eq!(repository.queue().unwrap(), vec![job.clone()]);
    assert!(Repository::new(&store, &other).queue().unwrap().is_empty());
    assert!(!job.state.pending());

    job.transition(Transition::Retry, now).unwrap();

    assert_eq!(job.state, QueueState::Running(ticket));
    assert!(job.state.pending());

    job.transition(Transition::Finish, now).unwrap();
    repository.save_item(&job).unwrap();

    assert_eq!(repository.queue().unwrap()[0].state, QueueState::Finished);
    assert!(job.transition(Transition::Retry, now).is_err());
}
