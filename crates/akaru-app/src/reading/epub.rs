use std::{
    collections::HashMap,
    fs::File,
    io::{Cursor, Read},
    path::Path,
};

use akaru_html::Selection;
use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};
use url::Url;
use zip::ZipArchive;

use super::ReadingError;

const MAX_XML_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 24 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct BookPosition {
    pub spine: u32,
    pub block: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookTocEntry {
    pub title: String,
    pub position: BookPosition,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BookBlockKind {
    #[default]
    Paragraph,
    Heading,
    Quote,
    ListItem,
    Image,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BookBlock {
    pub kind: BookBlockKind,
    pub text: String,
    pub markdown: String,
    pub image: Option<String>,
    pub(super) xhtml: String,
    anchors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookSpine {
    pub title: String,
    pub blocks: Vec<BookBlock>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    pub title: String,
    pub author: String,
    pub toc: Vec<BookTocEntry>,
    pub spine: Vec<BookSpine>,
    pub(super) declared_language: Option<String>,
    pub(crate) images: HashMap<String, Vec<u8>>,
}

impl Book {
    pub fn from_path(path: &Path) -> Result<Self, ReadingError> {
        let file = File::open(path).map_err(|source| ReadingError::File {
            path: path.to_owned(),
            source,
        })?;

        Self::from_archive(file)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadingError> {
        Self::from_archive(Cursor::new(bytes))
    }

    fn from_archive(source: impl std::io::Read + std::io::Seek) -> Result<Self, ReadingError> {
        let archive = ZipArchive::new(source)?;
        let mut archive = EpubArchive {
            archive,
            remaining: MAX_TOTAL_BYTES,
        };

        let container = archive.text("META-INF/container.xml")?;
        let container = parse_xml(&container)?;
        let package_path = container
            .descendants()
            .find(|node| node.has_tag_name("rootfile"))
            .and_then(|node| node.attribute("full-path"))
            .ok_or(ReadingError::EpubPackage)?;
        let package_base = archive_base(package_path)?;
        let package = archive.text(package_path)?;
        let package = parse_xml(&package)?;
        let metadata = package
            .descendants()
            .find(|node| node.has_tag_name("metadata"));
        let metadata_value = |name| {
            metadata
                .and_then(|node| node.children().find(|node| node.has_tag_name(name)))
                .and_then(|node| node.text())
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let manifest = package
            .descendants()
            .find(|node| node.has_tag_name("manifest"))
            .ok_or(ReadingError::EpubPackage)?;
        let spine = package
            .descendants()
            .find(|node| node.has_tag_name("spine"))
            .ok_or(ReadingError::EpubPackage)?;
        let items: HashMap<_, _> = manifest
            .children()
            .filter(|node| node.has_tag_name("item"))
            .filter_map(|node| Some((node.attribute("id")?, node)))
            .collect();
        let mut content = Vec::new();
        let mut paths = Vec::new();
        let mut images = HashMap::new();

        for item in spine.children().filter(|node| node.has_tag_name("itemref")) {
            let item = item
                .attribute("idref")
                .and_then(|id| items.get(id))
                .ok_or(ReadingError::EpubPackage)?;
            let href = item.attribute("href").ok_or(ReadingError::EpubPackage)?;
            let path = archive_reference(&package_base, href)?.0;
            let source = archive.text(&path)?;
            let base = archive_base(&path)?;
            let mut blocks = html_blocks(&source);

            for block in &mut blocks {
                if let Some(image) = block.image.take()
                    && let Ok((path, _)) = archive_reference(&base, &image)
                {
                    if !images.contains_key(&path)
                        && let Ok(bytes) = archive.entry(&path, MAX_IMAGE_BYTES)
                    {
                        images.insert(path.clone(), bytes);
                    }

                    if images.contains_key(&path) {
                        block.image = Some(path);
                    }
                }
            }

            if blocks.is_empty() {
                continue;
            }

            let title = blocks
                .iter()
                .find(|block| block.kind == BookBlockKind::Heading)
                .map_or_else(
                    || format!("Section {}", content.len() + 1),
                    |block| block.text.clone(),
                );

            paths.push(path);
            content.push(BookSpine { title, blocks });
        }

        if content.is_empty() {
            return Err(ReadingError::EmptyBook);
        }

        let mut book = Self {
            title: metadata_value("title"),
            author: metadata_value("creator"),
            declared_language: Some(metadata_value("language")).filter(|tag| !tag.is_empty()),
            toc: Vec::new(),
            spine: content,
            images,
        };
        let nav = manifest.children().find(|node| {
            node.attribute("properties")
                .is_some_and(|items| items.split_whitespace().any(|item| item == "nav"))
        });
        let ncx = spine.attribute("toc").and_then(|id| items.get(id)).copied();

        if let Some(nav) = nav.or(ncx)
            && let Some(href) = nav.attribute("href")
            && let Ok((nav_path, _)) = archive_reference(&package_base, href)
            && let Ok(xml) = archive.text(&nav_path)
            && let Ok(base) = archive_base(&nav_path)
        {
            book.toc = parse_toc(
                &xml,
                &base,
                &paths,
                &book.spine,
                nav.has_tag_name("item") && ncx == Some(nav),
            );
        }

        if book.toc.is_empty() {
            book.toc = book
                .spine
                .iter()
                .enumerate()
                .map(|(index, spine)| BookTocEntry {
                    title: spine.title.clone(),
                    position: BookPosition {
                        spine: index as u32,
                        block: 0,
                    },
                })
                .collect();
        }

        Ok(book)
    }

    pub fn from_html(title: String, html: &str) -> Result<Self, ReadingError> {
        Self::from_web_chapter(title, html, None)
    }

    pub(super) fn from_web_chapter(
        title: String,
        html: &str,
        base_url: Option<&str>,
    ) -> Result<Self, ReadingError> {
        let mut blocks = html_blocks(html);
        let base = base_url.and_then(super::http_url);

        for block in &mut blocks {
            if let Some(name) = block.image.take() {
                let url = base
                    .as_ref()
                    .and_then(|base| base.join(&name).ok())
                    .and_then(|url| super::http_url(url.as_str()))
                    .or_else(|| super::http_url(&name));

                block.image = url.map(Into::into);
            }
        }

        if blocks.is_empty() {
            return Err(ReadingError::EmptyBook);
        }

        let toc = vec![BookTocEntry {
            title: title.clone(),
            position: BookPosition::default(),
        }];
        let spine = vec![BookSpine {
            title: title.clone(),
            blocks,
        }];

        Ok(Self {
            title,
            author: String::new(),
            toc,
            spine,
            declared_language: None,
            images: HashMap::new(),
        })
    }

    pub fn position(&self, offset: usize) -> BookPosition {
        let mut remaining = offset;

        for (index, item) in self.spine.iter().enumerate() {
            if remaining < item.blocks.len() || index + 1 == self.spine.len() {
                return BookPosition {
                    spine: index as u32,
                    block: remaining.min(item.blocks.len().saturating_sub(1)) as u32,
                };
            }

            remaining -= item.blocks.len();
        }

        BookPosition::default()
    }

    pub fn offset(&self, position: BookPosition) -> usize {
        let index = (position.spine as usize).min(self.spine.len().saturating_sub(1));
        let preceding: usize = self
            .spine
            .iter()
            .take(index)
            .map(|item| item.blocks.len())
            .sum();
        let block = self.spine.get(index).map_or(0, |item| {
            (position.block as usize).min(item.blocks.len().saturating_sub(1))
        });

        preceding + block
    }

    pub fn blocks(&self) -> impl Iterator<Item = &BookBlock> {
        self.spine.iter().flat_map(|item| &item.blocks)
    }
}

struct EpubArchive<R> {
    archive: ZipArchive<R>,
    remaining: usize,
}

impl<R: std::io::Read + std::io::Seek> EpubArchive<R> {
    fn entry(&mut self, path: &str, limit: usize) -> Result<Vec<u8>, ReadingError> {
        let mut output = Vec::new();
        let limit = limit.min(self.remaining);

        self.archive
            .by_name(path)?
            .take(limit as u64 + 1)
            .read_to_end(&mut output)
            .map_err(|source| ReadingError::File {
                path: path.into(),
                source,
            })?;

        if output.len() > limit {
            return Err(ReadingError::BookEntryTooLarge { path: path.into() });
        }

        self.remaining -= output.len();

        Ok(output)
    }

    fn text(&mut self, path: &str) -> Result<String, ReadingError> {
        let bytes = self.entry(path, MAX_XML_BYTES)?;

        String::from_utf8(bytes).map_err(|source| ReadingError::BookEncoding {
            path: path.into(),
            source,
        })
    }
}

pub(super) fn parse_xml(xml: &str) -> Result<Document<'_>, ReadingError> {
    let options = ParsingOptions {
        allow_dtd: true,
        nodes_limit: 200_000,
        ..ParsingOptions::default()
    };

    Ok(Document::parse_with_options(xml, options)?)
}

fn archive_base(path: &str) -> Result<Url, ReadingError> {
    let mut url = Url::parse("https://epub.invalid/").expect("static EPUB origin");

    url.path_segments_mut()
        .map_err(|()| ReadingError::EpubReference)?
        .extend(path.split('/'));

    Ok(url)
}

fn archive_reference(base: &Url, href: &str) -> Result<(String, Option<String>), ReadingError> {
    let url = base.join(href).map_err(|_| ReadingError::EpubReference)?;

    if url.origin() != base.origin() {
        return Err(ReadingError::EpubReference);
    }

    let decode = |segment: &str| {
        percent_encoding::percent_decode_str(segment)
            .decode_utf8()
            .map(|value| value.into_owned())
            .map_err(|_| ReadingError::EpubReference)
    };
    let path = decode(url.path().trim_start_matches('/'))?;
    let fragment = url.fragment().map(decode).transpose()?;

    Ok((path, fragment))
}

fn parse_toc(
    xml: &str,
    base: &Url,
    paths: &[String],
    spine: &[BookSpine],
    ncx: bool,
) -> Vec<BookTocEntry> {
    let Ok(document) = parse_xml(xml) else {
        return Vec::new();
    };
    let scope = document
        .descendants()
        .find(|node| {
            if ncx {
                node.has_tag_name("navMap")
            } else {
                node.has_tag_name("nav")
                    && node.attributes().any(|attr| {
                        attr.name() == "type"
                            && attr.value().split_whitespace().any(|part| part == "toc")
                    })
            }
        })
        .or_else(|| document.descendants().find(|node| node.has_tag_name("nav")));

    scope
        .into_iter()
        .flat_map(|node| node.descendants())
        .filter_map(|node| {
            let (title, href) = if ncx && node.has_tag_name("navPoint") {
                let label = node
                    .children()
                    .find(|child| child.has_tag_name("navLabel"))?;
                let link = node
                    .children()
                    .find(|child| child.has_tag_name("content"))?;

                (node_text(label), link.attribute("src")?)
            } else if !ncx && node.has_tag_name("a") {
                (node_text(node), node.attribute("href")?)
            } else {
                return None;
            };
            let (path, anchor) = archive_reference(base, href).ok()?;
            let index = paths.iter().position(|item| item == &path)?;

            let block = anchor
                .as_ref()
                .and_then(|id| {
                    spine[index]
                        .blocks
                        .iter()
                        .position(|block| block.anchors.contains(id))
                })
                .unwrap_or_default();

            Some(BookTocEntry {
                title,
                position: BookPosition {
                    spine: index as u32,
                    block: block as u32,
                },
            })
        })
        .collect()
}

pub(super) fn node_text(node: Node<'_, '_>) -> String {
    normalized(
        &node
            .descendants()
            .filter(Node::is_text)
            .filter_map(|node| node.text())
            .collect::<String>(),
    )
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn html_blocks(html: &str) -> Vec<BookBlock> {
    let root = akaru_html::Document::parse(html).root();
    let body = root.find("body").first();
    let mut blocks = Vec::new();

    collect_blocks(if body.is_empty() { &root } else { &body }, &mut blocks, 0);

    blocks
}

fn collect_blocks(selection: &Selection, blocks: &mut Vec<BookBlock>, depth: usize) {
    if depth >= 96 {
        return;
    }

    let start = blocks.len();

    // Each recursive call handles exactly one node. Inspect its borrowed tag
    // once instead of compiling several CSS selectors per block and text node.
    let tag = selection.tag_name();

    if matches!(
        tag,
        Some("head" | "style" | "script" | "svg" | "iframe" | "object" | "noscript" | "template")
    ) {
        return;
    }

    if tag == Some("img") {
        blocks.push(BookBlock {
            kind: BookBlockKind::Image,
            text: selection.attr("alt").unwrap_or_default(),
            image: selection.attr("src"),
            ..BookBlock::default()
        });
    } else if let Some(kind) = match tag {
        Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6") => Some(BookBlockKind::Heading),
        Some("blockquote") => Some(BookBlockKind::Quote),
        Some("li") => Some(BookBlockKind::ListItem),
        Some("p" | "pre" | "figcaption") => Some(BookBlockKind::Paragraph),
        _ => None,
    } {
        let text = normalized(&selection.text());
        let markdown = normalized(&inline_markup(selection, depth, InlineFormat::Markdown));
        let xhtml = normalized(&inline_markup(selection, depth, InlineFormat::Xhtml));

        if !text.is_empty() {
            blocks.push(BookBlock {
                kind,
                text,
                markdown,
                xhtml,
                ..BookBlock::default()
            });
        }

        for image in selection.find("img").iter() {
            collect_blocks(&image, blocks, depth + 1);
        }
    } else if tag.is_some() || !selection.contents().is_empty() {
        for child in selection.contents().iter() {
            collect_blocks(&child, blocks, depth + 1);
        }
    } else {
        let text = normalized(&selection.text());

        if !text.is_empty() {
            blocks.push(BookBlock {
                markdown: escape_markdown(&text),
                xhtml: escape_xml(&text),
                text,
                ..BookBlock::default()
            });
        }
    }

    if let Some(block) = blocks.get_mut(start)
        && let Some(anchor) = selection.attr("id").or_else(|| selection.attr("name"))
    {
        block.anchors.push(anchor);
    }
}

#[derive(Clone, Copy)]
enum InlineFormat {
    Markdown,
    Xhtml,
}

fn inline_markup(selection: &Selection, depth: usize, format: InlineFormat) -> String {
    let tag = selection.tag_name();

    if depth >= 96
        || matches!(
            tag,
            Some("style" | "script" | "iframe" | "object" | "template" | "img")
        )
    {
        return String::new();
    }

    if tag == Some("br") {
        return " ".to_owned();
    }

    let children = selection.contents();
    let text = if children.is_empty() {
        let text = selection.text();

        match format {
            InlineFormat::Markdown => escape_markdown(&text),
            InlineFormat::Xhtml => escape_xml(&text),
        }
    } else {
        children
            .iter()
            .map(|node| inline_markup(&node, depth + 1, format))
            .collect()
    };
    let core = text.trim();

    if core.is_empty() {
        return text;
    }

    let (open, close) = if matches!(tag, Some("strong" | "b")) {
        match format {
            InlineFormat::Markdown => ("**", "**"),
            InlineFormat::Xhtml => ("<strong>", "</strong>"),
        }
    } else if matches!(tag, Some("em" | "i")) {
        match format {
            InlineFormat::Markdown => ("*", "*"),
            InlineFormat::Xhtml => ("<em>", "</em>"),
        }
    } else {
        return text;
    };

    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len();

    format!("{}{open}{core}{close}{}", &text[..start], &text[end..])
}

pub(super) fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn escape_markdown(text: &str) -> String {
    let mut escaped = String::new();

    for character in text.chars() {
        if "\\`*_{}[]()#+-.!<>|".contains(character) {
            escaped.push('\\');
        }

        escaped.push(character);
    }

    escaped
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::{Book, BookBlockKind, BookPosition};

    #[test]
    fn chapter_markup_preserves_inline_styles_text_and_nested_images() {
        let book = Book::from_html("Example".into(),
            "<article>Lead <h2>Title</h2><p>One <b>bold</b><br>two <i>quiet</i><img alt='map' src='https://example.org/a.png'></p><script>hidden</script><li>Tail</li></article>").unwrap();
        let blocks = &book.spine[0].blocks;

        assert_eq!(blocks.len(), 5);
        assert_eq!(blocks[0].text, "Lead");
        assert_eq!(blocks[1].kind, BookBlockKind::Heading);
        assert_eq!(blocks[2].markdown, "One **bold** two *quiet*");
        assert_eq!(
            blocks[2].xhtml,
            "One <strong>bold</strong> two <em>quiet</em>"
        );
        assert_eq!(blocks[3].kind, BookBlockKind::Image);
        assert_eq!(blocks[3].text, "map");
        assert_eq!(blocks[4].kind, BookBlockKind::ListItem);
    }

    #[test]
    fn reads_epub_spine_navigation_emphasis_and_relative_images() {
        let mut fixture = ZipWriter::new(Cursor::new(Vec::new()));

        for (path, xml) in [
            (
                "META-INF/container.xml",
                "<container><rootfiles><rootfile full-path='OPS/book.opf'/></rootfiles></container>",
            ),
            (
                "OPS/book.opf",
                "<package><metadata xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:title>Star Charts</dc:title></metadata><manifest><item id='b' href='b.xhtml'/><item id='a' href='text/a.xhtml'/><item id='toc' href='nav.xhtml' properties='nav'/></manifest><spine><itemref idref='a'/><itemref idref='b'/></spine></package>",
            ),
            (
                "OPS/nav.xhtml",
                "<html xmlns:epub='http://www.idpf.org/2007/ops'><body><nav epub:type='toc'><ol><li><a href='text/a.xhtml#dock'>At the dock</a></li><li><a href='b.xhtml'>Departure</a></li></ol></nav></body></html>",
            ),
            (
                "OPS/text/a.xhtml",
                "<html><body><h1>Maps</h1><p id='dock'>A <em>quiet</em> dock.</p><img src='../plate%201.png' alt='Chart'/></body></html>",
            ),
            (
                "OPS/b.xhtml",
                "<body><blockquote>Follow the stars.</blockquote><ol><li>North</li></ol></body>",
            ),
            ("OPS/plate 1.png", "fixture"),
        ] {
            fixture
                .start_file(path, SimpleFileOptions::default())
                .unwrap();
            fixture.write_all(xml.as_bytes()).unwrap();
        }

        let book = Book::from_bytes(&fixture.finish().unwrap().into_inner()).unwrap();

        assert_eq!(book.title, "Star Charts");
        assert_eq!(book.toc[0].position, BookPosition { spine: 0, block: 1 });
        assert_eq!(book.toc[1].position, BookPosition { spine: 1, block: 0 });
        assert_eq!(book.spine[0].blocks[1].markdown, "A *quiet* dock\\.");
        assert_eq!(book.spine[1].blocks[0].kind, BookBlockKind::Quote);
        assert_eq!(book.spine[1].blocks[1].kind, BookBlockKind::ListItem);
        assert_eq!(book.images["OPS/plate 1.png"], b"fixture");

        for index in 0..book.blocks().count() {
            assert_eq!(book.offset(book.position(index)), index);
        }
    }
}
