function unload() {
    callDBus("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting", "unloadScript", "SCRIPT_ID");
}

function follow(player) {
    const above = player.keepAbove;
    const skipped = player.skipTaskbar;
    const original = {x: player.x, y: player.y, width: player.width, height: player.height};
    const deadline = new QTimer();
    let placed = false;

    function changed() {
        if (!placed && player.width <= MAX_WIDTH) {
            placed = true;
            deadline.stop();
            const area = workspace.clientArea(KWin.PlacementArea, player);
            player.keepAbove = true;
            player.skipTaskbar = true;
            player.frameGeometry = {
                x: area.x + Math.max(0, area.width - player.width - MARGIN_RIGHT),
                y: area.y + Math.max(0, area.height - player.height - MARGIN_BOTTOM),
                width: player.width,
                height: player.height
            };
        } else if (placed && (player.width >= 1024 || player.fullScreen || player.maximizeMode !== 0)) {
            player.frameGeometryChanged.disconnect(changed);
            player.keepAbove = above;
            player.skipTaskbar = skipped;
            if (!player.fullScreen && !player.maximizeMode) {
                player.frameGeometry = original;
            }
            unload();
        }
    }

    deadline.singleShot = true;
    deadline.timeout.connect(unload);
    deadline.start(3000);
    player.closed.connect(unload);
    player.frameGeometryChanged.connect(changed);
}

const player = workspace.windowList().find(w => w.pid === PROCESS_ID && w.normalWindow && w.captionNormal === "akaru");
if (player) {
    follow(player);
} else {
    unload();
}
