const novel = {
    id: "rezero",
    title: "Re:ZERO -Starting Life in Another World-",
    synopsis: "Stranded in a strange capital, Subaru tries to repay the girl who helped him. Each time he dies, he wakes up earlier in the day with memories nobody else shares.",
    cover: "https://s4.anilist.co/file/anilistcdn/media/manga/cover/medium/bx85737-WkWOr5EgwPyo.jpg",
    banner: "https://s4.anilist.co/file/anilistcdn/media/manga/banner/85737-jCG8ine3fTDr.png"
};

function searchKey(title) {
    return title.toLowerCase().replace(/[\s:’'“”"\-–—]+/g, "");
}

class Provider {
    listNovels() {
        return [novel];
    }

    search(input) {
        const key = searchKey(typeof input === "string" ? input : input.query);
        if (searchKey(novel.title).includes(key) ||
            this.findChapters(novel.id).some(chapter => searchKey(chapter.title).includes(key))) {
            return this.listNovels();
        }
        return [];
    }

    findNovel(id) {
        if (id !== novel.id) {
            throw new Error("Unknown novel");
        }
        const { author, groups, categories } = $akaru.assets.readJson("novel.json");
        return {
            ...novel,
            author,
            groups,
            categories,
            anilistId: 85737,
            genres: ["Fantasy", "Drama", "Psychological", "Thriller"],
            status: "Releasing"
        };
    }

    findChapters(id) {
        return id === novel.id ? $akaru.assets.readJson("chapters.json") : [];
    }

    findChapterContent(id) {
        if (typeof id !== "string" || !/^[a-f0-9]{24}$/.test(id)) {
            throw new Error("Invalid chapter ID");
        }
        return { html: $akaru.assets.readText("chapters/" + id + ".html") };
    }
}
