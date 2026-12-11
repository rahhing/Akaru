class Provider {
    search({ query }) {
        return query.toLowerCase().includes("star") ? [{ id: "charts", title: "Star Charts" }] : [];
    }

    findNovel(id) {
        return { id, title: "Star Charts", author: "A. Doe", synopsis: "A journey through uncharted waters." };
    }

    findChapters(id) {
        return [{ id: id + "-departure", title: "Departure", number: 1 }];
    }

    findChapterContent(id) {
        return { html: "<h1>" + id + "</h1><p>The tide <em>turned</em>.</p>" };
    }
}
