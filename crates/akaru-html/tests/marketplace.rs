use akaru_html::{Document, Selection, SelectorError, validate_selector};

const MARKETPLACE_SELECTORS: &[&str] = &[
    "a",
    "img",
    "span",
    "script",
    "a.card-footer-item, a[href^=\"magnet:\"]",
    "iframe",
    ".chapterdate",
    ".chapternum",
    ".eph-num>a",
    ".title",
    ".ultimosAnimesHomeItemInfosNome",
    "a[href^='magnet:']",
    "div",
    "h3",
    "li",
    "#chapterlist>ul",
    ".name",
    ".post-title",
    ".post-title a",
    ".tab-thumb img",
    "[data-code][data-title]",
    "a.manga-title",
    "a.ori-chl-corps[href]",
    "a.thumb",
    "a.thumb img",
    "a.unit",
    "a[data-number][data-id]",
    "category",
    "div#page>img",
    "div.aniContainer a",
    "div.chapters-wrapper",
    "div.chapters-wrapper>div.chapter",
    "div.comics-grid>div.entry",
    "div.ultimosAnimesHomeItem a",
    "div.volume-chapters",
    "div.volume-element",
    "h1",
    "h3 a",
    "h4",
    "h6",
    "input[name=\"token\"][value]",
    "li.wp-manga-chapter",
    "p",
    "span.d-inline-block",
    "span.d-title",
    "span.ori-chl-date[title]",
    "span.pg-dlv__meta",
    "span.pg-dlv__q",
    "table.listing td.desc-top",
    "td.desc-bot",
    "td.stats",
    "td.web a[href*='details.php']",
    "ul.episodios > li",
    "#aba-1",
    "#2",
    "#chapter-list",
    "#content_player_0",
    "#dle-content",
    "#list-items",
    "#pembed iframe",
    "#playex iframe",
    "#quick-search-result > div > a",
    "#source-player-1 iframe",
    "#watch-iframe",
    ".chapter-name",
    ".chapter-time",
    ".manga-cover",
    ".manga-title a[href], a.manga-title[href]",
    ".ac__dub-badge",
    ".ani.poster .meta .right",
    ".ani.poster.tip a",
    ".c-tabs-item__content, .tab-content-wrap, .c-tabs-item, .row.c-tabs-item__content",
    ".caption",
    ".card-title",
    ".chdate, .chnew, .new, .label, span.hot",
    ".col-dl",
    ".col-le .tl-le",
    ".col-se .tl-se",
    ".col-size",
    ".content table tr",
    ".cr-hero-names__main",
    ".entry-title",
    ".ep-range a",
    ".ep-status.dub",
    ".ep-status.sub",
    ".ep-status.total",
    ".ep-tile",
    ".episode",
    ".episode-navigation a:has(span.lista)",
    ".epl-num",
    ".eplister ul li a",
    ".film-name",
    ".flex-1",
    ".gallery-title",
    ".infotable tr",
    ".item-thumb a img",
    ".lang-group[data-id=\"12\"] button.server-video",
    ".lib-grid",
    ".mg_alternative .summary-content",
    ".new_player_selector option",
    ".nv-info-episode-grid article.nv-info-episode-item",
    ".oe-panneau-scan",
    ".page-break",
    ".page-content-listing",
    ".page-img",
    ".page-num",
    ".panel-body .row div.col-md-1",
    ".post-content_item.mg_alternative .summary-content",
    ".post-content_item.mg_release .summary-content",
    ".post-title h3 a, .post-title h4 a, .post-title a",
    ".poster-label_text",
    ".poster-short_title",
    ".rail>a",
    ".readed",
    ".readed__img",
    ".readed__img img",
    ".readed__title a",
    ".reading-content",
    ".reading-content .page-break.no-gaps",
    ".reading-content img, .page-break img, img.wp-manga-chapter-img",
    ".row.c-tabs-item__content",
    ".sb",
    ".search-page .berrors",
    ".search-result",
    ".servers .type[data-type=\"sub\"] li[data-link-id]",
    ".slink a",
    ".sorattl h3",
    ".soraurl",
    ".subj",
    ".swiper-episode-anime .swiper-slide > a",
    ".tab-thumb a",
    ".text-ellipsis",
    ".text-text-accent",
    ".title a",
    ".title-ep",
    ".tl-meta-size",
    ".tl-torrent-name",
    ".tt",
    ".ultimosAnimesHomeItemImg img",
    ".ultimosEpisodiosHomeItemInfosNome",
    ".ultimosEpisodiosHomeItemInfosNum",
    ".w-percentile",
    ".wp-manga-chapter",
    ".wp-manga-chapter, .chapter-li, .listing-chapters_wrap li",
    ".wp-manga-chapter-img",
    "[class*='cast'] [class*='item'], [class*='cast-list'] [class*='item'], [class*='person']",
    "[class*='name']",
    "[data-cid]",
    "[data-embed-id]",
    "[data-en-title]",
    "[data-link-id]",
    "[data-nt-title]",
    "[data-utc]",
    "a img",
    "a.absolute.inset-0",
    "a.card-footer-item[href*='/download/']",
    "a.chapter-link",
    "a.chapter-link[href]",
    "a.chapter-link[title]",
    "a.film-poster-ahref",
    "a.fs-2.fw-medium",
    "a.fw-medium",
    "a.mangaPopover[href], a[href]",
    "a.mov-t.nowrap",
    "a.name.d-title",
    "a.name.d-title, a.d-title",
    "a.nv-info-episode-main",
    "a.poster-short",
    "a.torrent-dwn[data-id]",
    "a.torrent-title-link",
    "a[data-ids]",
    "a[data-num]",
    "a[href$='.torrent']",
    "a[href$='/magnet']",
    "a[href*=\"/capitulo-\"]",
    "a[href*=\"/manga/\"]",
    "a[href*='/actor/']",
    "a[href*='/episode-'], option[data-redirect*='/episode-']",
    "a[href*='/gallery/']",
    "a[href*='/list?title_no=']",
    "a[href*='/manhwa/']",
    "a[href*='/viewer?']",
    "a[href*='/watch/']",
    "a[href]",
    "a[href], img, source, meta, div, span",
    "article.boxAN a",
    "article.bs",
    "article.episode-item",
    "article.group\\/item",
    "button",
    "cf-cookie",
    "chapter-page",
    "dd.chlist a",
    "div > a > div.mt-3",
    "div > a > div.text-xs.text-secondary",
    "div > div.flex > div",
    "div picture img",
    "div#archive-content article.item, article.w_item_b",
    "div#dle-content .flw-item",
    "div#dle-content .short-story, .movie-item",
    "div#torrents-day-1 table tbody tr",
    "div.AbasBox div.Aba",
    "div.add-block-wrapper",
    "div.bge",
    "div.bgei img",
    "div.container div.border-border div#chapters div.grid-cols-1 a",
    "div.container div.my-3.justify-end > div",
    "div.epnumber",
    "div.film-list>div.item",
    "div.flex.items-center",
    "div.in-grid.episode-shown",
    "div.item",
    "div.item-slide",
    "div.itemA a",
    "div.item_ep a.b_flex",
    "div.kan a",
    "div.kan h3",
    "div.manga_series_list table tr",
    "div.mctnx div.soraddl",
    "div.mov-m",
    "div.mov.clearfix",
    "div.mySlides.fade img",
    "div.nbloc1-2",
    "div.numerando",
    "div.other-episodes.more-same-eps div.in-grid.episode-shown",
    "div.pag_episodes div.item > a:has(i.fa-th)",
    "div.page-break img.wp-manga-chapter-img",
    "div.page-item-detail.manga",
    "div.page-wrap",
    "div.result-item article",
    "div.row.c-tabs-item__content",
    "div.search_result div.manga_search_item",
    "div.series_sub_chapter_list div a",
    "div.server.active>ul.episodes>li.episode",
    "div.text-muted",
    "div.thumb img",
    "div.thumbnail > a",
    "div.title",
    "div.title_anime",
    "div.type[data-type=\"dub\"]",
    "div.ultimosAnimesHomeItem",
    "div.ultimosEpisodiosHomeItem",
    "div.w-full:has(div.kira-anime)",
    "div.widget-body center a",
    "div[class*=\"mx-auto\"][class*=\"flex\"][class*=\"flex-col\"]",
    "div[class='eps']",
    "div[data-summary] > div",
    "footer",
    "form#rk_madara_redirect",
    "h2",
    "h3.ac__title",
    "h3.asn-search-result-title",
    "h3.panel-title",
    "h5 .ep",
    "h5 .title",
    "header h3.text-lead",
    "img.card-media",
    "img.item-slide-image",
    "img.klazy.ww",
    "img.reader-page",
    "img.rk-img.h-auto",
    "input[name=chapter_id]",
    "input[name=manga_id]",
    "input[name=rt]",
    "li div.post-one.clearfix",
    "li.short-list_item",
    "mark",
    "meta[name=\"csrf-token\"]",
    "p.asn-search-meta",
    "p.font-semibold.leading-snug.line-clamp-2",
    "p.title",
    "reader-scan img",
    "script[type=\"text/javascript\"]",
    "script[type='text/javascript']",
    "section.flex-1 img",
    "select[name='dubbing'] option",
    "select[name='series'] option",
    "select[name='source'] option",
    "select[name='source'] option:first",
    "source",
    "span.add-block",
    "span.block-sai",
    "span.copy-to-clipboard",
    "span.cover img",
    "span.grow > span",
    "span.oe-panneau-nom",
    "span.text-truncate",
    "span.title",
    "span[class*=\"flex-1\"][class*=\"text-sm\"]",
    "span[class*=\"hidden\"][class*=\"shrink-0\"]",
    "span[class*=\"text-[.7rem]\"][class*=\"sm:block\"]",
    "strong",
    "table.post-index > tbody > tr",
    "table.search-table tbody tr",
    "table.table tbody tr",
    "td",
    "td.action > a",
    "td.d-none",
    "td.date time",
    "td.item-title[data-num]",
    "td.judulseries a",
    "td.size",
    "td.text-left a[href^='/']",
    "td.title > span.label-team > a",
    "td.title > span.title > a",
    "td:first-child a",
    "template",
    "title",
    "tr.item-row",
    "tr[data-torrent-id]",
    "ul#playeroptionsul li",
    "ul.clstyle",
    "ul.content-pagination > li:nth-last-child(2) > a",
    "ul.ep-range li > a",
    "ul.movie-lines li",
    "ul.tabs_videos li",
    "video-player",
    "video>source",
    ".search-wrap .c-tabs-item, .c-tabs-item, .page-item-detail, .row.c-tabs-item",
    "h3 a, .post-title h3 a, .post-title a, h2 a",
    ".listing-chapters_wrap .wp-manga-chapter",
    ".page-break img, .text-left img, .reading-content .page-break img",
    ".entry-content img, .chapter-content img, .wp-manga-chapter-img",
    ".listing-chapters_wrap li.wp-manga-chapter, .main li.wp-manga-chapter, li.wp-manga-chapter",
    ".reading-content img.wp-manga-chapter-img",
    ".page-break img.wp-manga-chapter-img",
    ".in-grid",
    "div[class*='grid']",
    ".item-summary",
    ".related-reading-wrap",
    ".popular-item-wrap",
    ".col-md-zarat",
    ".c-page__content",
    "#watch-main",
    "[id*='watch'][data-id]",
    "main [data-id]",
    "#megaplay-player",
    "[id*='player'][data-id]",
    "[class^=\"ori-chl-nom\"], [class*=\" ori-chl-nom\"]",
    "div.mwidth > a:containsOwn(»)",
];

const UNSUPPORTED_BY_GOQUERY: &[&str] = &["select[name='source'] option:first"];

const SITE: &str = r#"<!DOCTYPE html>
<html><head>
<meta name="csrf-token" content="tok123">
<script type="text/javascript">var data = {"a": 1};</script>
<title>Site</title>
</head><body>
<div class="c-tabs-item"><div class="row c-tabs-item__content">
  <div class="tab-thumb"><a href="/manga/one/"><img src="/one.jpg"></a></div>
  <div class="post-title"><h3><a href="/manga/one/">One Piece</a></h3></div>
  <div class="post-content_item mg_alternative"><div class="summary-content"> Alt </div></div>
</div></div>
<div class="listing-chapters_wrap"><ul>
  <li class="wp-manga-chapter"><a href="/manga/one/capitulo-2/">Chapter 2</a><span class="chapter-release-date"><i>Jan 2</i></span></li>
  <li class="wp-manga-chapter"><a href="/manga/one/capitulo-1/">Chapter 1</a></li>
</ul></div>
<div class="reading-content"><div class="page-break no-gaps"><img class="wp-manga-chapter-img" src="/p1.jpg"></div><div class="page-break no-gaps"><img class="wp-manga-chapter-img" src="/p2.jpg"></div></div>
<table class="post-index"><tbody>
<tr><td class="title"><span class="label-team"><a href="/team">Team</a></span><span class="title"><a href="/t/1">Show 01</a></span></td><td class="size">1 GB</td><td><a href="magnet:?xt=1">M</a><a href="/f/1.torrent">T</a></td></tr>
<tr><td class="title"><span class="title"><a href="/t/2">Show 02</a></span></td><td class="size">2 GB</td><td><a class="card-footer-item" href="/download/2">D</a><a href="magnet:?xt=2">M</a></td></tr>
</tbody></table>
<ul class="content-pagination"><li><a href="?p=1">1</a></li><li><a href="?p=2">2</a></li><li><a href="?p=3">3</a></li><li><a href="?p=next">&raquo;</a></li></ul>
<div class="mwidth"><a href="?page=2">Next &raquo;</a><a href="?page=0">&laquo; Prev</a></div>
<select name="source"><option value="1">One</option><option value="2">Two</option></select>
<input name="chapter_id" value="77"><input name="manga_id" value="5">
<article class="group/item"><a href="/x">X</a></article>
<div class="episode-navigation"><a href="/prev"><span class="lista">List</span></a><a href="/next">Next</a></div>
<div class="w-full"><div class="kira-anime">K</div></div><div class="w-full"></div>
<div class="pag_episodes"><div class="item"><a href="/all"><i class="fa-th"></i></a></div><div class="item"><a href="/n"><i class="fa-next"></i></a></div></div>
<div class="servers"><div class="type" data-type="sub"><ul><li data-link-id="11">S1</li></ul></div><div class="type" data-type="dub"><ul><li data-link-id="21">D1</li></ul></div></div>
<span class="text-[.7rem] sm:block">tiny</span>
<div class="block ori-chl-nom-x"><span class="ori-chl-nom">Name</span></div>
<div class="cast-list"><div class="cast-item">A</div><div class="person">B</div></div>
<main><div id="watch-main" data-id="900"></div><div id="megaplay-player" data-id="m-1"></div></main>
<template><div data-code="c" data-title="t">tpl</div></template>
<cf-cookie></cf-cookie><video-player><video><source src="/v.mp4"></video></video-player>
<reader-scan><img src="/r1.jpg"></reader-scan>
<table class="infotable"><tr><td>Key</td><td>Val</td></tr></table>
</body></html>"#;

fn site() -> Selection {
    Document::parse(SITE).root()
}

fn attributes(selection: &Selection, name: &str) -> Vec<String> {
    selection
        .iter()
        .map(|node| node.attr(name).unwrap_or_default())
        .collect()
}

fn texts(selection: &Selection) -> Vec<String> {
    selection.iter().map(|node| node.text()).collect()
}

#[test]
fn every_marketplace_selector_compiles_like_cascadia() {
    let unexpected: Vec<(&str, SelectorError)> = MARKETPLACE_SELECTORS
        .iter()
        .filter(|selector| !UNSUPPORTED_BY_GOQUERY.contains(selector))
        .filter_map(|selector| {
            validate_selector(selector)
                .err()
                .map(|error| (*selector, error))
        })
        .collect();

    assert!(unexpected.is_empty(), "{unexpected:?}");
    assert!(
        UNSUPPORTED_BY_GOQUERY
            .iter()
            .all(|selector| validate_selector(selector).is_err())
    );
}

#[test]
fn every_marketplace_selector_runs_against_a_page() {
    let root = site();

    for selector in MARKETPLACE_SELECTORS {
        let found = root.find(selector);

        assert_eq!(found.filter(selector).len(), found.len(), "{selector:?}");
        assert_eq!(found.is(selector), !found.is_empty(), "{selector:?}");
    }
}

#[test]
fn madara_style_search_and_chapters() {
    let root = site();

    let containers =
        root.find(".c-tabs-item, .tab-content-wrap, .c-tabs-item, .row.c-tabs-item__content");
    let title = containers.find(".post-title h3 a, .post-title h4 a, .post-title a");
    let chapters = root.find("li.wp-manga-chapter");

    assert_eq!(containers.len(), 2);
    assert_eq!(texts(&title), ["One Piece"]);
    assert_eq!(
        attributes(&root.find(".tab-thumb img"), "src"),
        ["/one.jpg"]
    );
    assert_eq!(
        root.find(".post-content_item.mg_alternative .summary-content")
            .text()
            .trim(),
        "Alt"
    );
    assert_eq!(chapters.len(), 2);
    assert_eq!(
        root.find(".listing-chapters_wrap .wp-manga-chapter").len(),
        2
    );
    assert_eq!(
        root.find(".wp-manga-chapter, .chapter-li, .listing-chapters_wrap li")
            .len(),
        2
    );
    assert_eq!(
        attributes(&chapters.find("a"), "href"),
        ["/manga/one/capitulo-2/", "/manga/one/capitulo-1/"]
    );
    assert_eq!(chapters.first().find("span i").text(), "Jan 2");
    assert_eq!(root.find(r#"a[href*="/capitulo-"]"#).len(), 2);
    assert_eq!(root.find(r#"a[href*="/manga/"]"#).len(), 4);
}

#[test]
fn madara_style_reader_pages() {
    let root = site();

    let pages = root.find(".reading-content img, .page-break img, img.wp-manga-chapter-img");

    assert_eq!(attributes(&pages, "src"), ["/p1.jpg", "/p2.jpg"]);
    assert_eq!(root.find(".reading-content .page-break.no-gaps").len(), 2);
    assert_eq!(
        root.find("div.page-break img.wp-manga-chapter-img").len(),
        2
    );
}

#[test]
fn torrent_table_rows() {
    let root = site();

    let rows = root.find("table.post-index > tbody > tr");
    let first = rows.first();
    let second = rows.eq(1);

    assert_eq!(rows.len(), 2);
    assert_eq!(
        texts(&rows.find("td.title > span.title > a")),
        ["Show 01", "Show 02"]
    );
    assert_eq!(first.find("td.title > span.label-team > a").text(), "Team");
    assert!(second.find("td.title > span.label-team > a").is_empty());
    assert_eq!(
        attributes(&first.find("a[href^='magnet:']"), "href"),
        ["magnet:?xt=1"]
    );
    assert_eq!(
        attributes(
            &second.find(r#"a.card-footer-item, a[href^="magnet:"]"#),
            "href"
        ),
        ["/download/2", "magnet:?xt=2"]
    );
    assert_eq!(
        attributes(&root.find("a.card-footer-item[href*='/download/']"), "href"),
        ["/download/2"]
    );
    assert_eq!(
        attributes(&rows.find("a[href$='.torrent']"), "href"),
        ["/f/1.torrent"]
    );
    assert_eq!(texts(&rows.find("td.size")), ["1 GB", "2 GB"]);
    assert_eq!(rows.find("td:first-child a").len(), 3);
    assert_eq!(
        root.find(".infotable tr").find("td:first-child").text(),
        "Key"
    );
}

#[test]
fn pagination_and_navigation() {
    let root = site();

    let before_last = root.find("ul.content-pagination > li:nth-last-child(2) > a");
    let next_page = root.find("div.mwidth > a:containsOwn(»)");

    assert_eq!(before_last.text(), "3");
    assert_eq!(attributes(&next_page, "href"), ["?page=2"]);
    assert!(
        root.find("div.mwidth > a:containsOwn(«)")
            .is("[href='?page=0']")
    );
    assert_eq!(
        attributes(&root.find(".episode-navigation a:has(span.lista)"), "href"),
        ["/prev"]
    );
    assert_eq!(root.find("div.w-full:has(div.kira-anime)").len(), 1);
    assert_eq!(
        attributes(
            &root.find("div.pag_episodes div.item > a:has(i.fa-th)"),
            "href"
        ),
        ["/all"]
    );
}

#[test]
fn form_fields_and_meta() {
    let root = site();

    let sources = root.find("select[name='source'] option");
    let unsupported_first = root.find("select[name='source'] option:first");

    assert_eq!(attributes(&sources, "value"), ["1", "2"]);
    assert!(unsupported_first.is_empty());
    assert_eq!(unsupported_first.attr("value"), None);
    assert_eq!(sources.first().attr("value").as_deref(), Some("1"));
    assert_eq!(
        root.find("input[name=chapter_id]").attr("value").as_deref(),
        Some("77")
    );
    assert_eq!(
        root.find("input[name=manga_id]").attr("value").as_deref(),
        Some("5")
    );
    assert_eq!(
        root.find(r#"meta[name="csrf-token"]"#)
            .attr("content")
            .as_deref(),
        Some("tok123")
    );
    assert_eq!(
        root.find(r#"script[type="text/javascript"]"#).text(),
        r#"var data = {"a": 1};"#
    );
    assert_eq!(root.find("script[type='text/javascript']").len(), 1);
}

#[test]
fn escaped_and_bracketed_class_selectors() {
    let root = site();

    assert_eq!(
        root.find(r"article.group\/item a").attr("href").as_deref(),
        Some("/x")
    );
    assert_eq!(
        root.find(r#"span[class*="text-[.7rem]"][class*="sm:block"]"#)
            .text(),
        "tiny"
    );
    assert_eq!(
        root.find(
            "[class*='cast'] [class*='item'], [class*='cast-list'] [class*='item'], [class*='person']"
        )
        .len(),
        2
    );
}

#[test]
fn class_prefix_lookup_from_origines_extensions() {
    let root = site();

    let block = root.find("div.block");
    let by_prefix = root.find(r#"[class^="ori-chl-nom"], [class*=" ori-chl-nom"]"#);
    let inside_block = block.find(r#"[class^="ori-chl-nom"], [class*=" ori-chl-nom"]"#);

    assert_eq!(by_prefix.len(), 2);
    assert!(by_prefix.first().is("div.block"));
    assert_eq!(inside_block.text(), "Name");
}

#[test]
fn data_id_lookups() {
    let root = site();

    let series = ["#watch-main", "[id*='watch'][data-id]", "main [data-id]"];
    let player = ["#megaplay-player", "[id*='player'][data-id]"];

    assert!(
        series
            .iter()
            .all(|selector| root.find(selector).first().attr("data-id").as_deref() == Some("900"))
    );
    assert!(
        player
            .iter()
            .all(|selector| root.find(selector).first().attr("data-id").as_deref() == Some("m-1"))
    );
    assert_eq!(
        root.find(".servers .type[data-type=\"sub\"] li[data-link-id]")
            .attr("data-link-id")
            .as_deref(),
        Some("11")
    );
    assert_eq!(root.find(r#"div.type[data-type="dub"]"#).text(), "D1");
}

#[test]
fn custom_elements_and_templates() {
    let root = site();

    assert_eq!(root.find("cf-cookie").len(), 1);
    assert_eq!(root.find("video-player").len(), 1);
    assert_eq!(
        root.find("video>source").attr("src").as_deref(),
        Some("/v.mp4")
    );
    assert_eq!(
        root.find("reader-scan img").attr("src").as_deref(),
        Some("/r1.jpg")
    );
    assert_eq!(root.find("[data-code][data-title]").text(), "tpl");
    assert_eq!(
        root.find("template").html().as_deref(),
        Some(r#"<div data-code="c" data-title="t">tpl</div>"#)
    );
}
