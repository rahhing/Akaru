class Provider {
    listNovels() {
        return $akaru.assets.readJson("catalog.json");
    }

    search({ query }) {
        return this.listNovels().filter(book => book.title.toLowerCase().includes(query.toLowerCase()));
    }

    findNovel(id) {
        const book = this.listNovels().find(item => item.id === id);
        return {
            ...book, author: "The Lantern Collective", status: "Ongoing", genres: ["Fantasy", "Adventure", "Mystery"],
            categories: [
                { id: "storm", order: 2, title: "The Storm Gate", parent: "port", description: "A sudden storm seals the trade route. The crew of the Meridian sets out to find the lost passage through the mountains.", cover: "asset:1.png", banner: "asset:storm.png", anilistId: 42 },
                { id: "port", order: 1, title: "Departure", description: "A mapmaker inherits an atlas that changes every night. Following a trail of vanishing islands, she boards a ship bound for the edge of the known world.", cover: "asset:0.png", banner: "asset:sky.png" },
                { id: "north", order: 3, title: "Northern Lights", description: "An unexpected signal draws the expedition north.", cover: "asset:2.png" }
            ]
        };
    }

    findChapters(id) {
        const chapters = [];
        const names = ["The compass", "Across the bay", "A promise", "The long night", "Last light", "Tidal charts", "Echoes", "Sunrise", "The pass", "A stranger", "The letter", "Homeward"];
        for (const category of ["port", "storm", "north"]) {
            for (let i = 0; i < names.length; i++) {
                const number = chapters.length + 1;
                chapters.push({ id: id + "-" + number, number, category, title: names[i] });
            }
        }
        return chapters;
    }

    findChapterContent(id) {
        return { html: $akaru.assets.readText("chapter.html") };
    }
}
