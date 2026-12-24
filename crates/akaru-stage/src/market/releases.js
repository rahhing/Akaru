class Provider {
    getSettings() {
        return { canSmartSearch: true, smartSearchFilters: ["episodeNumber"], supportsAdult: false, type: "main" };
    }

    release() {
        return {
            name: "[Harbour] Fixture Anime - 01 [720p].mkv", episodeNumber: 1, resolution: "720p",
            releaseGroup: "Harbour", seeders: 1, size: 25000000, formattedSize: "25 MB",
            infoHash: "HASH", magnetLink: "PLACE", isBestRelease: true, date: "2026-12-01"
        };
    }

    search() {
        return [this.release()];
    }

    smartSearch(options) {
        return options.batch ? [] : [this.release()];
    }

    getTorrentInfoHash() {
        return "HASH";
    }

    getTorrentMagnetLink() {
        return "PLACE";
    }

    getLatest() {
        return [this.release()];
    }
}
