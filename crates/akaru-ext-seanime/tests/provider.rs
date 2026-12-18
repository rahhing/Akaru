#[path = "../../../fixtures/extensions/http_server.rs"]
mod common;

use std::{collections::BTreeMap, sync::Arc};

use akaru_ext_seanime::{
    AssetStore, ExtensionKind, NovelKind, ProviderError, SeanimeManifest, SeanimeProvider,
    SeanimeProviderSpec,
    types::{
        AnimeSearchOptions, EpisodeDetails, Media, NovelSearchOptions, OnlinestreamSearchOptions,
        ProviderSettings,
    },
};
use akaru_net::AddressPolicy;
use serde_json::json;

use crate::common::{Reply, serve};

const STREAM_PROVIDER: &str = r#"
type Result = { id: string; title: string; url: string; subOrDub: "sub" | "dub" };

class Provider {
    private base = "{{baseUrl}}";

    getSettings() {
        return { episodeServers: ["main"], supportsDub: $getUserPreference("dub") === "true" };
    }

    async search(opts: { query: string }): Promise<Result[]> {
        const res = await fetch(`${this.base}/search?q=${encodeURIComponent(opts.query)}`, {
            headers: { Referer: this.base, "X-Number": 5 as any },
        });
        if (res.cookies.sid !== "1" || res.headers["Content-Type"] !== "text/html" || !res.ok) throw new Error("response shape");
        const $ = LoadDoc(res.text());
        const results: Result[] = [];
        $("div.card").each((i, el) => {
            results.push({ id: el.attr("data-id")!, title: el.find("h3").text().trim(), url: el.find("a").attr("href")!, subOrDub: "sub" });
        });
        $store.set("lastQuery", opts.query);
        return results;
    }

    async findEpisodes(id: string) {
        const res = await fetch(`${this.base}/api/episodes`, { method: "POST", body: { id } });
        const data = res.json();
        return data.episodes.map((ep: any) => ({ ID: ep.id, Number: String(ep.n), URL: ep.u, title: null }));
    }

    async findEpisodeServer(episode: any, server: string) {
        const cipher = CryptoJS.AES.decrypt("U2FsdGVkX19m9qTSLq9Z6pIG6Bgl6mAMC7DpQvqoWeE=", "secret");
        const plain = cipher.toString(CryptoJS.enc.Utf8);
        const roundTrip = CryptoJS.AES.decrypt(CryptoJS.AES.encrypt("again", "k").toString(), "k").toString(CryptoJS.enc.Utf8);
        const b64 = Buffer.from("héllo", "utf8").toString("base64");
        return {
            server,
            headers: { Referer: "https://example.org/", Origin: "https://example.org" },
            videoSources: [{ url: `${this.base}/${plain}/${roundTrip}/${b64}.m3u8`, type: "m3u8", quality: "1080p", subtitles: [] }],
        };
    }
}
"#;

const TORRENT_PROVIDER: &str = r#"
class Provider {
    async getSettings() {
        return { canSmartSearch: false, smartSearchFilters: [], supportsAdult: false, type: "main" };
    }

    async search(opts) {
        const parsed = $habari.parse("[SubsPlease] Sousou no Frieren - 05 (1080p) [ABCD1234].mkv");
        const res = await fetch("{{baseUrl}}/file.torrent");
        const magnet = $torrentUtils.getMagnetLinkFromTorrentData(res.text());
        return [{
            name: parsed.title,
            episodeNumber: parsed.episode_number ? Number(parsed.episode_number[0]) : -1,
            resolution: parsed.video_resolution,
            releaseGroup: parsed.release_group,
            magnetLink: magnet,
            seeders: "12",
            size: 1.5e9,
            provider: "spoofed",
        }];
    }

    async smartSearch(opts) { return [] }
    async getTorrentInfoHash(torrent) { return torrent.infoHash }
    async getTorrentMagnetLink(torrent) { return torrent.magnetLink }
    async getLatest() { return [] }
}
"#;

const NESTED_ARROW_PROVIDER: &str = r#"
class Base {
    label() { return "base"; }
}

class Provider extends Base {
    prefix = "show";
    titled = (name) => [name].map((n) => [n].map(() => this.prefix + ":" + n)[0])[0];

    getSettings() { return { episodeServers: ["main"], supportsDub: false }; }

    label() { return "child"; }

    async search(opts) {
        const words = [opts.query, "two"];
        const ids = words.filter(() => words.some(() => this.keep()));
        const blocks = words.map((word, index) => {
            const inner = () => [word].map(() => `${this.titled(word)}-${index}`);
            return inner()[0];
        });
        const extra = this.extra();
        return ids.map((id, index) => ({
            id: `${id}-${extra}`,
            title: blocks[index],
            url: "",
            subOrDub: "sub",
        }));
    }

    extra() {
        const parents = [1].map(() => [1].map(() => super.label())[0]);
        const counted = function () { return [1].map(() => [1].map(() => arguments.length)[0])[0]; };
        return `${parents[0]}-${counted(1, 2, 3)}`;
    }

    keep() { return true; }
    async findEpisodes(id) { return []; }
    async findEpisodeServer(episode, server) { return { server, headers: {}, videoSources: [] }; }
}
"#;

fn bencoded(value: &str) -> String {
    format!("{}:{value}", value.len())
}

fn torrent_file() -> Vec<u8> {
    let mut info = format!(
        "d{}i3e{}{}{}i16384e{}20:",
        bencoded("length"),
        bencoded("name"),
        bencoded("ep.mkv"),
        bencoded("piece length"),
        bencoded("pieces")
    )
    .into_bytes();

    info.extend((0..20).map(|byte| 0xe0 + byte as u8));
    info.push(b'e');

    let mut torrent = format!(
        "d{}{}{}",
        bencoded("announce"),
        bencoded("udp://tracker.example:80"),
        bencoded("info")
    )
    .into_bytes();

    torrent.extend(&info);
    torrent.push(b'e');
    torrent
}

fn manifest(id: &str, kind: &str, language: &str) -> SeanimeManifest {
    serde_json::from_value(json!({
        "id": id,
        "name": id,
        "version": "1.0.0",
        "type": kind,
        "language": language,
        "userConfig": {
            "version": 1,
            "fields": [
                { "type": "text", "name": "baseUrl", "label": "Base URL", "default": "https://unused.invalid" },
                { "type": "switch", "name": "dub", "label": "Dub", "default": "false" }
            ]
        }
    }))
    .unwrap()
}

async fn load(manifest: SeanimeManifest, payload: &str, base: &str) -> SeanimeProvider {
    let mut spec = SeanimeProviderSpec::new(manifest, payload.to_owned());

    spec.network.address_policy = AddressPolicy::AllowPrivate;
    spec.saved_preferences = vec![
        ("baseUrl".to_owned(), base.to_owned()),
        ("dub".to_owned(), "true".to_owned()),
    ];
    SeanimeProvider::load(spec, tokio::runtime::Handle::current())
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn typescript_stream_provider_runs_end_to_end() {
    let server = serve(BTreeMap::from([
        (
            "/search".to_owned(),
            Reply::ok(
                "text/html",
                r#"<div class="card" data-id="a1"><h3> Frieren </h3><a href="/anime/a1">x</a></div>
                   <div class="card" data-id="b2"><h3>Frieren 2</h3><a href="/anime/b2">y</a></div>"#,
            )
            .with_header("Set-Cookie", "sid=1; Path=/; HttpOnly"),
        ),
        (
            "/api/episodes".to_owned(),
            Reply::ok("application/json", r#"{"episodes":[{"id":"e1","n":1,"u":"/w/1"},{"id":"e2","n":2,"u":"/w/2"}]}"#),
        ),
    ]))
    .await;
    let provider = load(
        manifest("stream-test", "onlinestream-provider", "typescript"),
        STREAM_PROVIDER,
        &server.base,
    )
    .await;

    let probe = provider.probe().await.unwrap();

    assert!(probe.provider_defined);
    assert!(
        probe
            .missing_methods(ExtensionKind::OnlinestreamProvider)
            .is_empty()
    );

    let ProviderSettings::OnlinestreamProvider(settings) = provider.settings().await.unwrap()
    else {
        panic!("wrong settings kind");
    };

    assert_eq!(settings.episode_servers, vec!["main".to_owned()]);
    assert!(settings.supports_dub);

    let results = provider
        .search_streams(&OnlinestreamSearchOptions {
            media: Media::default(),
            query: "frieren".to_owned(),
            dub: false,
            year: 2023,
        })
        .await
        .unwrap();

    assert_eq!(results.len(), 2);
    assert_eq!(results[0].id, "a1");
    assert_eq!(results[0].title, "Frieren");
    assert_eq!(results[1].url, "/anime/b2");

    let episodes = provider.find_episodes("a1").await.unwrap();

    assert_eq!(episodes.len(), 2);
    assert_eq!(episodes[1].number, 2);
    assert_eq!(episodes[1].provider, "stream-test");

    let server_info = provider
        .find_episode_server(
            &EpisodeDetails {
                id: "e1".to_owned(),
                number: 1,
                ..EpisodeDetails::default()
            },
            "main",
        )
        .await
        .unwrap();

    assert_eq!(
        server_info.headers.get("Referer").map(String::as_str),
        Some("https://example.org/")
    );
    assert_eq!(
        server_info.video_sources[0].url,
        format!("{}/hello satra/again/aMOpbGxv.m3u8", server.base)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn torrent_provider_uses_habari_and_binary_magnets() {
    let server = serve(BTreeMap::from([(
        "/file.torrent".to_owned(),
        Reply::ok("application/x-bittorrent", torrent_file()),
    )]))
    .await;
    let provider = load(
        manifest("torrent-test", "anime-torrent-provider", "javascript"),
        TORRENT_PROVIDER,
        &server.base,
    )
    .await;

    let torrents = provider
        .search_torrents(&AnimeSearchOptions {
            media: Media::default(),
            query: "frieren".to_owned(),
        })
        .await
        .unwrap();

    assert_eq!(torrents.len(), 1);

    let torrent = &torrents[0];

    assert_eq!(torrent.provider, "torrent-test");
    assert_eq!(torrent.name, "Sousou no Frieren");
    assert_eq!(torrent.episode_number, 5);
    assert_eq!(torrent.resolution, "1080p");
    assert_eq!(torrent.release_group, "SubsPlease");
    assert_eq!(torrent.seeders, 12);
    assert_eq!(torrent.size, 1_500_000_000);
    assert!(
        torrent.magnet_link.starts_with("magnet:?xt=urn:btih:"),
        "{}",
        torrent.magnet_link
    );
    assert!(
        torrent
            .magnet_link
            .ends_with("&dn=ep.mkv&tr=udp%3A%2F%2Ftracker.example%3A80")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn calling_a_method_of_another_kind_is_refused() {
    let server = serve(BTreeMap::new()).await;
    let provider = load(
        manifest("torrent-test", "anime-torrent-provider", "javascript"),
        TORRENT_PROVIDER,
        &server.base,
    )
    .await;

    let refused = provider.find_episodes("x").await;

    assert!(matches!(refused, Err(ProviderError::WrongKind { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_arrows_see_the_method_this() {
    let server = serve(BTreeMap::new()).await;
    let provider = load(
        manifest("arrow-test", "onlinestream-provider", "javascript"),
        NESTED_ARROW_PROVIDER,
        &server.base,
    )
    .await;

    let results = provider
        .search_streams(&OnlinestreamSearchOptions {
            media: Media::default(),
            query: "one".to_owned(),
            dub: false,
            year: 0,
        })
        .await
        .unwrap();

    assert_eq!(results.len(), 2);
    assert_eq!(results[0].id, "one-base-3");
    assert_eq!(results[0].title, "show:one-0");
    assert_eq!(results[1].title, "show:two-1");
}

#[tokio::test]
async fn novel_provider_manifest_and_runtime_calls() {
    let manifest: SeanimeManifest = serde_json::from_value(json!({
        "id": "novels-fixture", "type": "novel-provider", "language": "javascript"
    }))
    .unwrap();
    let fixture = include_str!("fixtures/novel-provider.js");

    let provider = SeanimeProvider::load(
        SeanimeProviderSpec::new(manifest.clone(), fixture.into()),
        tokio::runtime::Handle::current(),
    )
    .await
    .unwrap();
    let missing_provider = SeanimeProvider::load(
        SeanimeProviderSpec::new(
            manifest.clone(),
            "class Provider { search() { return []; } }".into(),
        ),
        tokio::runtime::Handle::current(),
    )
    .await
    .unwrap();
    let hits = provider
        .search_novels(&NovelSearchOptions {
            query: "Star".into(),
        })
        .await
        .unwrap();

    let details = provider.find_novel(&hits[0].id).await.unwrap();
    let chapters = provider.find_novel_chapters(&details.id).await.unwrap();
    let content = provider
        .find_chapter_content(&chapters[0].id)
        .await
        .unwrap();

    assert_eq!(manifest.kind, ExtensionKind::NovelProvider);
    assert_eq!(manifest.novel_kind, NovelKind::WebNovel);
    assert!(provider.list_novels().await.unwrap().is_empty());
    assert!(details.categories.is_empty());
    assert!(chapters[0].category.is_none());
    assert!(hits[0].cover.is_empty());
    assert!(
        provider
            .probe()
            .await
            .unwrap()
            .missing_methods(manifest.kind)
            .is_empty()
    );
    assert_eq!(
        missing_provider
            .probe()
            .await
            .unwrap()
            .missing_methods(manifest.kind),
        ["findNovel", "findChapters", "findChapterContent"]
    );
    assert_eq!(details.author, "A. Doe");
    assert_eq!(chapters[0].number, Some(1));
    assert!(content.into_html().contains("<em>turned</em>"));
}

#[tokio::test]
async fn script_asset_reads_are_confined_before_reaching_the_store() {
    #[derive(Debug)]
    struct Echo;

    impl AssetStore for Echo {
        fn read(&self, path: &str) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
            Ok(path.as_bytes().to_vec())
        }
    }

    let manifest = manifest("asset-test", "novel-provider", "javascript");
    let script = "class Provider { findChapterContent(path) { return { html: $akaru.assets.readText(path) }; } }";

    let mut spec = SeanimeProviderSpec::new(manifest, script.into());

    spec.assets = Some(Arc::new(Echo));

    let provider = SeanimeProvider::load(spec, tokio::runtime::Handle::current())
        .await
        .unwrap();
    let chapter = provider
        .find_chapter_content("volumes/one.html")
        .await
        .unwrap();

    assert_eq!(chapter.into_html(), "volumes/one.html");
    for path in [
        "../secret",
        "a/../secret",
        "/etc/data",
        "C:/file",
        "a\\file",
    ] {
        assert!(matches!(
            provider.find_chapter_content(path).await,
            Err(ProviderError::Call { .. })
        ));
    }
}
