import argparse
import json
import pathlib
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = pathlib.Path(__file__).resolve().parents[2]
ARTWORK = ROOT / "apple/Gallery/Resources/Artwork"
CLIP = next((ROOT / "fixtures/local-library").glob("*.mp4"))
NAMES = ["Northern Light", "Glass Harbor", "Distant Suns", "Orbit of Ash"]
SERVERS = {
    "jellyfin": dict(Id="fixture-jf", Version="10.10.0", ServerName="Screening Room", ProductName="Jellyfin Server"),
    "emby": dict(Id="fixture-emby", Version="4.8.0", ServerName="Studio Archive", ProductName="Emby Server"),
}


def movie(number):
    suffix = f" {number // 4 + 1}" if number >= 4 else ""

    return dict(
        Id=str(number),
        Name=NAMES[number % 4] + suffix,
        Type="Movie",
        ProductionYear=2020 + number % 5,
        Overview="A courier follows the northern lights across the frozen sea.",
        Genres=["Adventure", "Drama"],
        ImageTags={"Primary": "primary"},
        BackdropImageTags=["back"],
        RunTimeTicks=60_000_000,
        UserData=dict(Played=False, PlaybackPositionTicks=12_000_000),
    )


ITEMS = [movie(number) for number in range(84)]


def respond(kind, path, query, body):
    if path.endswith("Public"):
        return SERVERS[kind], "application/json"
    if path.endswith("Initiate"):
        return dict(Code="421321", Secret="fixture"), "application/json"
    if path.endswith("/Connect"):
        return dict(Authenticated=True), "application/json"
    if "Authenticate" in path:
        return dict(AccessToken="fixture", User=dict(Id="viewer", Name="viewer")), "application/json"
    if path.endswith("/Me"):
        return dict(Id="viewer"), "application/json"
    if path.endswith("/Views"):
        return dict(Items=[dict(Id="films", Name="Films", CollectionType="movies")]), "application/json"
    if path.endswith("/Resume"):
        return dict(Items=ITEMS[:2], TotalRecordCount=2), "application/json"
    if path.endswith("/Latest"):
        return ITEMS[2:10], "application/json"
    if path.endswith("/Items"):
        start = int(query.get("StartIndex", [0])[0])
        limit = int(query.get("Limit", [36])[0])
        term = query.get("SearchTerm", [""])[0].lower()
        matches = [item for item in ITEMS if term in item["Name"].lower()]

        return dict(Items=matches[start:start + limit], TotalRecordCount=len(matches)), "application/json"
    if "/Images/" in path:
        slot = "poster" if "Primary" in path else "hero"
        index = int(path.split("/")[2]) % 2 + 1

        return (ARTWORK / f"{slot}-{index}.png").read_bytes(), "image/png"
    if path.endswith("PlaybackInfo"):
        stream = dict(Type="Video", Codec="h264", Width=640, Height=360)
        source = dict(Id="source", Container="mp4", RunTimeTicks=60_000_000, SupportsDirectPlay=True, MediaStreams=[stream])

        return dict(PlaySessionId="play", MediaSources=[source]), "application/json"
    if "stream" in path:
        return CLIP.read_bytes(), "video/mp4"
    if path.startswith("/Sessions/"):
        print("progress", json.loads(body or b"{}").get("PositionTicks"), flush=True)

        return b"", "application/json"
    if path.split("/")[-1].isdigit():
        return movie(int(path.split("/")[-1])), "application/json"

    return dict(Items=[], TotalRecordCount=0), "application/json"


def handler(kind):
    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *arguments):
            pass

        def do_GET(self):
            url = urllib.parse.urlparse(self.path)
            query = urllib.parse.parse_qs(url.query)
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))

            print(self.command, url.path, flush=True)

            data, content_type = respond(kind, url.path, query, body)
            payload = data if isinstance(data, bytes) else json.dumps(data).encode()

            self.send_response(200 if payload else 204)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        do_POST = do_GET
        do_DELETE = do_GET

    return Fixture


def main():
    parser = argparse.ArgumentParser()

    parser.add_argument("--kind", choices=sorted(SERVERS), default="jellyfin")
    parser.add_argument("--port", type=int, default=18186)

    options = parser.parse_args()

    ThreadingHTTPServer(("127.0.0.1", options.port), handler(options.kind)).serve_forever()


if __name__ == "__main__":
    main()
