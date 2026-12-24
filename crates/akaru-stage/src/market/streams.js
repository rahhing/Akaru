class Provider {
    getSettings() {
        return { episodeServers: ["Harbour"], supportsDub: false };
    }

    search(options) {
        return [{ id: "fixture", title: options.media.romajiTitle, url: "PLACE", subOrDub: "sub" }];
    }

    findEpisodes(id) {
        return [1, 2, 3, 4].map(number => ({ id: id + number, number, url: "PLACE", title: "Episode " + number }));
    }

    findEpisodeServer(episode, server) {
        return { server, headers: {}, videoSources: [{ url: "PLACE", type: "mp4", quality: "720p", subtitles: [] }] };
    }
}
