import json
import os
import socket
import struct
import subprocess
import time
import zlib
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path

APP = "app.akaru.mobile"
ACTIVITY = f"{APP}/.AkaruActivity"
DRIVER = "app.akaru.finger/.Finger"
BACK, HOME, ENTER, DELETE, SLEEP, WAKE = 4, 3, 66, 67, 223, 224


@dataclass(frozen=True)
class Frame:
    x: float
    y: float
    width: float
    height: float

    @property
    def right(self):
        return self.x + self.width

    @property
    def bottom(self):
        return self.y + self.height

    @property
    def middle(self):
        return self.x + self.width / 2, self.y + self.height / 2

    @property
    def is_empty(self):
        return self.width <= 0 or self.height <= 0

    def holds(self, point):
        return self.x <= point[0] <= self.right and self.y <= point[1] <= self.bottom

    def meets(self, other):
        return (
            self.x < other.right
            and other.x < self.right
            and self.y < other.bottom
            and other.y < self.bottom
        )


@dataclass(frozen=True)
class Thing:
    name: str
    value: str
    kind: str
    frame: Frame
    is_field: bool
    is_secret: bool
    is_offered: bool
    is_chosen: bool
    is_focused: bool

    @property
    def is_button(self):
        return self.is_offered and not self.is_field

    def says(self, words):
        return words in self.name or words in self.value


class Picture:
    def __init__(self, raw):
        self.width, self.height = struct.unpack_from("<II", raw)
        self.pixels = raw[len(raw) - self.width * self.height * 4 :]

    def greys(self, frame, columns=64, rows=36):
        greys = []

        for row in range(rows):
            y = min(self.height - 1, max(0, int(frame.y + frame.height * (row + 0.5) / rows)))
            for column in range(columns):
                x = min(self.width - 1, max(0, int(frame.x + frame.width * (column + 0.5) / columns)))
                red, green, blue = struct.unpack_from("BBB", self.pixels, (y * self.width + x) * 4)
                greys.append((red * 299 + green * 587 + blue * 114) // 1000)

        return greys

    def store(self, path):
        line = self.width * 4
        rows = b"".join(
            b"\0" + self.pixels[start : start + line] for start in range(0, len(self.pixels), line)
        )
        head = struct.pack(">IIBBBBB", self.width, self.height, 8, 6, 0, 0, 0)

        with open(path, "wb") as file:
            file.write(b"\x89PNG\r\n\x1a\n")
            for kind, content in (b"IHDR", head), (b"IDAT", zlib.compress(rows, 1)), (b"IEND", b""):
                file.write(struct.pack(">I", len(content)) + kind + content)
                file.write(struct.pack(">I", zlib.crc32(kind + content)))


class Device:
    def __init__(self):
        self.serial = os.environ["ANDROID_SERIAL"]
        self.door = None
        self.driver = None
        self.density = int(self.shell("wm density").split()[-1]) / 160
        self.is_wide = self.is_wide_by_nature()

    def adb(self, *words, **options):
        done = subprocess.run(["adb", "-s", self.serial, *words], capture_output=True, **options)

        if done.returncode:
            raise RuntimeError(f"adb {' '.join(words)}: {done.stderr.decode().strip()}")

        return done.stdout

    def shell(self, words):
        return self.adb("shell", words).decode()

    def is_wide_by_nature(self):
        width, height = self.shell("wm size").split()[2].split("x")

        return int(width) > int(height)

    def open(self):
        self.shell(f"am force-stop {DRIVER.split('/')[0]}")
        self.driver = subprocess.Popen(
            ["adb", "-s", self.serial, "shell", "am", "instrument", "-w", DRIVER],
            stdout=subprocess.DEVNULL,
        )
        port = int(self.adb("forward", "tcp:0", "localabstract:akaru-finger"))
        end = time.monotonic() + 20

        while time.monotonic() < end:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=30) as door:
                    self.door = door.makefile("rw", encoding="utf-8")
                self.ask(do="look")
                return
            except (OSError, ValueError):
                self.leave_door()
                time.sleep(0.2)
        raise RuntimeError("the test driver did not start")

    def leave_door(self):
        if self.door:
            with suppress(OSError):
                self.door.close()
            self.door = None

    def close(self):
        self.leave_door()
        if self.driver:
            self.driver.terminate()

    def ask(self, **wish):
        self.door.write(json.dumps(wish) + "\n")
        self.door.flush()

        answer = json.loads(self.door.readline())

        if "refused" in answer:
            raise RuntimeError(answer["refused"])

        return answer

    def frame(self, place):
        return Frame(*(length / self.density for length in place))

    def look(self):
        seen = self.ask(do="look")
        things = [
            Thing(
                thing["name"],
                thing["value"],
                thing["kind"].rsplit(".")[-1],
                self.frame(thing["frame"]),
                thing["field"],
                thing["secret"],
                thing["offered"],
                thing["chosen"],
                thing["focused"],
            )
            for thing in seen["things"]
            if thing["package"] == APP
        ]
        keyboard = seen.get("keyboard")

        return things, keyboard and self.frame(keyboard)

    def keys(self):
        return {
            (key["name"] or key["value"]).lower(): self.frame(key["frame"])
            for key in self.ask(do="keys")["keys"]
            if key["name"] or key["value"]
        }

    def touch(self, *fingers):
        self.ask(
            do="touch",
            fingers=[
                [[at, x * self.density, y * self.density] for at, x, y in finger]
                for finger in fingers
            ],
        )

    def picture(self):
        return Picture(self.adb("exec-out", "screencap"))

    @property
    def screen(self):
        words = self.shell("dumpsys window displays | grep -m1 -o 'cur=[0-9]*x[0-9]*'")
        width, height = words.strip().removeprefix("cur=").split("x")

        return Frame(0, 0, int(width) / self.density, int(height) / self.density)

    def start(self, arguments):
        given = ",".join(argument.replace(",", "\\,") for argument in arguments)
        extra = f"--esa arguments '{given}'" if arguments else ""

        self.shell(f"am start -W -S -n {ACTIVITY} {extra}")

    def install(self, apk):
        self.adb("install", "-r", "-g", str(Path(apk)))
