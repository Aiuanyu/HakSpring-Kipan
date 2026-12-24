// Hakfa fork: in-app release notes sheet for macOS settings.

import SwiftUI

struct ReleaseNotesView: View {
    @Environment(DisplayLanguageStore.self) private var language
    @Environment(\.dismiss) private var dismiss

    let entries: [ReleaseNoteEntry]
    private let currentBaseVersion: String

    init(
        entries: [ReleaseNoteEntry] = ReleaseNotesStore.bundled,
        installedVersion: String = AppVersion.installed,
    ) {
        self.entries = entries
        currentBaseVersion = ReleaseNotesStore.baseVersion(of: installedVersion)
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            if entries.isEmpty {
                emptyState
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 14) {
                        ForEach(entries) { entry in
                            releaseCard(for: entry)
                        }
                    }
                    .padding(20)
                }
            }
            Divider()
            footer
        }
        .frame(width: 520, height: 480)
        .onAppear {
            ReleaseNotesBannerState.markSeen()
        }
    }

    private var header: some View {
        HStack {
            Label(language.string(.commonReleaseNotesTitle), systemImage: "sparkles")
                .font(.headline)
            Spacer()
            Button {
                dismiss()
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(.secondary)
                    .font(.title3)
            }
            .buttonStyle(.plain)
            .keyboardShortcut(.cancelAction)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
    }

    private var emptyState: some View {
        VStack(spacing: 10) {
            Image(systemName: "doc.text")
                .font(.largeTitle)
                .foregroundStyle(.secondary)
            Text(language.string(.commonReleaseNotesEmpty))
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func releaseCard(for entry: ReleaseNoteEntry) -> some View {
        let isCurrent = entry.version == currentBaseVersion
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text("v\(entry.version)")
                    .font(.title3.weight(.semibold))
                if isCurrent {
                    Text(language.string(.commonReleaseNotesCurrentBadge))
                        .font(.caption.weight(.medium))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 2)
                        .background(Color.accentColor.opacity(0.15))
                        .foregroundStyle(Color.accentColor)
                        .clipShape(Capsule())
                }
                Spacer()
                Text(entry.date)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if !entry.title.isEmpty {
                Text(entry.title)
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(.primary)
            }

            ForEach(Array(entry.sections.enumerated()), id: \.offset) { _, section in
                if !section.items.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        Label(sectionTitle(for: section.kind), systemImage: sectionIcon(for: section.kind))
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                        ForEach(Array(section.items.enumerated()), id: \.offset) { _, item in
                            HStack(alignment: .top, spacing: 6) {
                                Text("•")
                                    .foregroundStyle(.secondary)
                                Text(item)
                                    .font(.callout)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                    .padding(.top, 2)
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(nsColor: .controlBackgroundColor))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(isCurrent ? Color.accentColor.opacity(0.4) : Color.primary.opacity(0.08), lineWidth: 1),
        )
    }

    private var footer: some View {
        HStack {
            if let url = URL(string: "https://hakspring.pages.dev/kipan/") {
                Link(destination: url) {
                    Label(language.string(.commonReleaseNotesOpenWebsite), systemImage: "safari")
                }
            }
            Spacer()
            Button(language.string(.commonReleaseNotesDismissAction)) {
                dismiss()
            }
            .keyboardShortcut(.defaultAction)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
    }

    private func sectionTitle(for kind: String) -> String {
        switch kind {
        case "new": language.string(.commonReleaseNotesSectionNew)
        case "lexicon": language.string(.commonReleaseNotesSectionLexicon)
        default: language.string(.commonReleaseNotesSectionFixed)
        }
    }

    private func sectionIcon(for kind: String) -> String {
        switch kind {
        case "new": "plus.circle"
        case "lexicon": "book.closed"
        default: "wrench.and.screwdriver"
        }
    }
}
