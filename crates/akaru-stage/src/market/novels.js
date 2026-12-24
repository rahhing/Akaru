class Provider {
    listNovels() {
        return [
            { id: "atlas", title: "The Midnight Atlas", synopsis: "A map of the islands that rise after sunset." },
            { id: "garden", title: "A Garden in Winter" }
        ];
    }

    search({ query }) {
        return this.listNovels().filter(book => book.title.toLowerCase().includes(query.toLowerCase()));
    }

    findNovel(id) {
        return {
            ...this.listNovels().find(book => book.id === id),
            author: "The Lantern Collective",
            groups: [
                { id: "main", order: 1, title: "Main story" },
                { id: "side", order: 2, title: "Side stories" }
            ],
            categories: [
                { id: "port", order: 1, group: "main", title: "Departure" },
                { id: "storm", order: 2, group: "main", title: "The Storm Gate" },
                { id: "keeper", order: 3, group: "side", title: "The Lamp Keeper" }
            ]
        };
    }

    findChapters(id) {
        return [
            { id: id + "-1", number: 1, category: "port", title: "The compass" },
            { id: id + "-2", number: 2, category: "port", title: "Across the bay" },
            { id: id + "-3", number: 3, category: "storm", title: "Tidal charts" },
            { id: id + "-4", number: 4, category: "keeper", title: "A night without oil" }
        ];
    }

    findChapterContent(id) {
        return { html: "LINES" };
    }
}
