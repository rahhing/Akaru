class Provider {
    getSettings() {
        return { episodeServers: ["Primary", "Backup"], supportsDub: true };
    }

    async search(options) {
        const response = await fetch("{{base}}/titles/" + encodeURIComponent(options.query));
        return await response.json();
    }

    async findEpisodes(id) {
        const response = await fetch("{{base}}/series/" + encodeURIComponent(id));
        return await response.json();
    }

    async findEpisodeServer(episode, server) {
        const response = await fetch("{{base}}/streams/" + encodeURIComponent(episode.id) + "/" + server);
        return await response.json();
    }
}
