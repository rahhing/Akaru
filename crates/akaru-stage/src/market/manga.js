class Provider {
    getSettings() {
        return { supportsMultiLanguage: false, supportsMultiScanlator: false };
    }

    search(options) {
        return [{ id: "manga", title: "Fixture Manga", year: 2024 }];
    }

    findChapters(id) {
        return [1, 2, 3].map(number => ({
            id: id + "-" + number, url: "", title: "Chapter " + number + " - Tide " + number,
            chapter: String(number), index: number - 1
        }));
    }

    findChapterPages(id) {
        return [0, 1, 2, 3].map(index => ({ url: "PLACE" + id + "/" + index + ".jpg", index, headers: {} }));
    }
}
