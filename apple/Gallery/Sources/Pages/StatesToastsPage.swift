import AkaruUI
import SwiftUI

struct StatesToastsPage: View {
    let onAction: (String) -> Void

    @State private var notices = SampleData.notices

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SectionHeader("States & Notifications")

            GalleryGroupCard("ToastStack (Floating)") {
                VStack(alignment: .leading, spacing: 12) {
                    ToastStack(
                        notices: notices,
                        onAction: { notice in onAction(notice.heading) },
                        onDismiss: { notice in
                            notices.removeAll { $0.id == notice.id }
                        }
                    )

                    if notices.count < SampleData.notices.count {
                        AkaruButton("Restore toasts", intent: .grayOutline, size: .sm) {
                            notices = SampleData.notices
                        }
                    }
                }
            }

            GalleryGroupCard("ToastCard (Non-floating History Variants)") {
                VStack(spacing: 8) {
                    ToastCard(
                        notice: NoticeItem(
                            id: 10,
                            heading: "AniList rate limit active",
                            detail: "Cooling down before retrying metadata sync.",
                            tone: .warning,
                            statusText: "18s remaining"
                        ),
                        isFloating: false
                    )

                    ToastCard(
                        notice: NoticeItem(
                            id: 11,
                            heading: "AniList rate limit resolved",
                            tone: .warning,
                            statusText: "Cooldown ended"
                        ),
                        isFloating: false
                    )

                    ToastCard(
                        notice: NoticeItem(
                            id: 12,
                            heading: "Library sync finished",
                            detail: "All local episodes indexed.",
                            tone: .success
                        ),
                        isFloating: false
                    )
                }
            }

            GalleryGroupCard("WaitingIndicator, RouteLoadingBadge & Skeletons") {
                VStack(alignment: .leading, spacing: 14) {
                    WaitingIndicator(status: "Waiting for AniList authorization in your browser…", isActive: true)
                    WaitingIndicator(status: "Authorization timed out. Try again.", isActive: false, isFailed: true)
                    WaitingIndicator(status: "Connected to local library.", isActive: false, isFailed: false)

                    RouteLoadingBadge()

                    LoadingStateView(columns: 3, rowCount: 1)
                }
            }

            GalleryGroupCard("EmptyStateView & ErrorStateView") {
                VStack(spacing: 14) {
                    EmptyStateView(
                        icon: .downloads,
                        heading: "No downloads queued",
                        message: "Queued episodes, chapters, and offline sync transfers appear here."
                    )

                    EmptyStateView(
                        icon: .libraries,
                        heading: "Nothing to see",
                        message: "Connect a media server or add a local folder to browse your collection.",
                        actionTitle: "Add media source",
                        onAction: { onAction("Add source") }
                    )

                    ErrorStateView(
                        title: "Oops!",
                        message: "Could not load metadata from the media server.",
                        detail: "The server did not respond within 10 seconds.",
                        secondaryLabel: "Choose source",
                        onRetry: { onAction("Retry") },
                        onSecondary: { onAction("Choose source") }
                    )
                }
            }
        }
    }
}
