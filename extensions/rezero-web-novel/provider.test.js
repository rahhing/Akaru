const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

function fixture() {
    const groups = [
        { id: "main", title: "Main story", order: 1 },
        { id: "if", title: "IF stories", order: 2 }
    ];
    const categories = [
        { id: "arc", title: "The Harbour", order: 1, group: "main", cover: "asset:art/arc-1-cover.jpg", anilistId: 85737 },
        { id: "phase", parent: "arc", title: "The Ferry", order: 2 }
    ];
    const chapters = [
        { id: "ab".repeat(12), title: "High Tide", category: "arc", number: 1 },
        { id: "cd".repeat(12), title: "Passage", category: "phase", number: 2 }
    ];
    const files = {
        "novel.json": { author: "Anonymous", groups, categories },
        "chapters.json": chapters,
        ["chapters/" + chapters[1].id + ".html"]: "<p>Open water</p>"
    };
    const reads = [];
    function read(name) {
        reads.push(name);
        assert.ok(Object.hasOwn(files, name));
        return files[name];
    }
    const manifest = JSON.parse(fs.readFileSync(path.join(__dirname, "manifest.json")));
    const script = fs.readFileSync(path.join(__dirname, manifest.payloadURI), "utf8");
    const assets = { readJson: read, readText: read };
    const provider = vm.runInNewContext(script + "\nnew Provider()", { $akaru: { assets } });
    return { provider, reads, groups, categories, chapters };
}

test("listing preserves nested categories and chapter order without opening stories", () => {
    const { provider, reads, groups, categories, chapters } = fixture();
    const [item] = provider.listNovels();
    const details = provider.findNovel(item.id);

    assert.equal(details.title, item.title);
    assert.equal(details.anilistId, 85737);
    assert.deepEqual(details.groups, groups);
    assert.equal(details.categories[0].cover, "asset:art/arc-1-cover.jpg");
    assert.equal(details.categories[1].cover, undefined);
    assert.deepEqual(details.categories, categories);
    assert.deepEqual(provider.findChapters(item.id), chapters);
    assert.deepEqual(reads, ["novel.json", "chapters.json"]);
});

test("title and chapter queries find the same book", () => {
    const { provider, reads } = fixture();
    const [book] = provider.listNovels();

    assert.equal(provider.search("rezero")[0].id, book.id);
    assert.equal(provider.search({ query: "HIGH tide" })[0].id, book.id);
    assert.equal(provider.search("island").length, 0);
    assert.deepEqual(reads, ["chapters.json", "chapters.json"]);
});

test("only the requested chapter is read and invalid IDs cannot form paths", () => {
    const { provider, chapters, reads } = fixture();
    const content = provider.findChapterContent(chapters[1].id);

    assert.equal(content.html, "<p>Open water</p>");
    assert.throws(() => provider.findChapterContent("../novel"), /Invalid chapter ID/);
    assert.deepEqual(reads, ["chapters/" + chapters[1].id + ".html"]);
});
