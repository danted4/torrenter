import SwiftUI

/// A torrent job's files in place of the job list: search, all/none, then
/// the files grouped by folder with a checkbox, size and bar each. Every tick
/// or untick is applied at once (`EngineOwner.setFiles`).
struct FilesView: View {
    @ObservedObject var list: FileList
    /// Actions and the job title only; not observed here.
    let owner: EngineOwner
    let colors: Palette
    @State private var query = ""

    var body: some View {
        if let files = list.files {
            content(files)
        } else {
            Spacer(minLength: 0)
        }
    }

    private func content(_ files: JobFilesView) -> some View {
        let all = files.groups.flatMap(\.files)
        let chosen = Set(all.filter(\.selected).map(\.id))
        let groups: [FileGroupView] = files.groups.compactMap { group in
            let kept = group.files.filter { fileMatches(folder: group.folder, name: $0.name, query: query) }
            return kept.isEmpty ? nil : FileGroupView(folder: group.folder, files: kept)
        }
        let shown = groups.flatMap { $0.files.map(\.id) }
        let allState = checkOf(selected: shown.filter { chosen.contains($0) }.count, total: shown.count)
        let title = owner.jobs.first { $0.id == files.id }?.title ?? ""
        return VStack(alignment: .leading, spacing: 10) {
            PageBar(name: "files", detail: title, note: "\(chosen.count) of \(all.count)", colors: colors) {
                owner.filesOpen = nil
            }
            TextField("", text: $query, prompt: Text("search files").foregroundColor(colors.dim))
                .font(.system(size: 14, design: .monospaced))
                .foregroundColor(colors.fg)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(colors.row)
                .overlay(RoundedRectangle(cornerRadius: 2).stroke(colors.dim, lineWidth: 1))
            Button {
                if !shown.isEmpty {
                    owner.setFiles(toggledFiles(chosen, shown, on: allState != .on))
                }
            } label: {
                HStack(spacing: 10) {
                    CheckGlyph(state: allState, colors: colors)
                    Text(query.trimmingCharacters(in: .whitespaces).isEmpty ? "all" : "all shown")
                        .font(.system(size: 13, design: .monospaced))
                        .foregroundColor(colors.dim)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            hairline
            if groups.isEmpty {
                Text("no files match that search")
                    .font(.system(.body, design: .monospaced))
                    .foregroundColor(colors.dim)
                Spacer(minLength: 0)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(groups, id: \.folder) { group in
                            if !group.folder.isEmpty {
                                folderRow(group, chosen: chosen)
                            }
                            ForEach(group.files, id: \.id) { file in
                                fileRow(file, indented: !group.folder.isEmpty, chosen: chosen)
                            }
                        }
                    }
                    .padding(.bottom, 24)
                }
            }
        }
    }

    private var hairline: some View {
        Rectangle()
            .fill(mix(colors.rowAlt, colors.dim, 0.35))
            .frame(height: 1)
    }

    private func folderRow(_ group: FileGroupView, chosen: Set<UInt32>) -> some View {
        let ids = group.files.map(\.id)
        let on = group.files.filter(\.selected).count
        let state = checkOf(selected: on, total: group.files.count)
        return VStack(spacing: 0) {
            Button {
                owner.setFiles(toggledFiles(chosen, ids, on: state != .on))
            } label: {
                HStack(spacing: 10) {
                    CheckGlyph(state: state, colors: colors)
                    Text(group.folder)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundColor(colors.fg)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: 8)
                    Text("\(on) of \(group.files.count)")
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundColor(colors.dim)
                }
                .padding(.top, 12)
                .padding(.bottom, 8)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            hairline
        }
    }

    private func fileRow(_ file: FileRowView, indented: Bool, chosen: Set<UInt32>) -> some View {
        let fraction = fileFraction(have: file.have, size: file.size)
        let ink = file.selected ? colors.fg : colors.dim
        return VStack(spacing: 0) {
            Button {
                owner.setFiles(toggledFiles(chosen, [file.id], on: !file.selected))
            } label: {
                HStack(spacing: 10) {
                    CheckGlyph(state: file.selected ? .on : .off, colors: colors)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(file.name)
                            .font(.system(size: 13, design: .monospaced))
                            .foregroundColor(ink)
                            .lineLimit(1)
                            .truncationMode(.middle)
                        HStack(spacing: 8) {
                            Text(formatSize(file.size))
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundColor(colors.dim)
                                .frame(width: 96, alignment: .leading)
                            ProgressView(value: fraction)
                                .tint(file.selected ? colors.fg : mix(colors.fg, colors.dim, 0.75))
                            Text("\(Int(fraction * 100))%")
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundColor(colors.dim)
                                .frame(width: 40, alignment: .trailing)
                        }
                    }
                }
                .padding(.leading, indented ? 14 : 0)
                .padding(.vertical, 8)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            hairline
        }
    }
}

/// A small square checkbox in the theme's ink: a tick when on, a bar for some.
struct CheckGlyph: View {
    let state: Check
    let colors: Palette

    var body: some View {
        ZStack {
            switch state {
            case .on:
                RoundedRectangle(cornerRadius: 3).fill(colors.fg)
                Image(systemName: "checkmark")
                    .font(.system(size: 10, weight: .heavy))
                    .foregroundColor(colors.bg)
            case .some:
                RoundedRectangle(cornerRadius: 3).stroke(colors.fg, lineWidth: 1.5)
                RoundedRectangle(cornerRadius: 1).fill(colors.fg).frame(width: 9, height: 2)
            case .off:
                RoundedRectangle(cornerRadius: 3).stroke(colors.dim, lineWidth: 1.5)
            }
        }
        .frame(width: 18, height: 18)
        .accessibilityValue(state == .on ? "selected" : state == .some ? "partly selected" : "not selected")
    }
}

/// The first line of every inner page (settings, a job's files): "← name",
/// an optional detail and a note on the right, then a hairline. The arrow and
/// the name go back (the header never changes).
struct PageBar: View {
    /// The height of the row under the header on every screen (the links'
    /// 44 pt tap height).
    static let rowHeight: CGFloat = 44

    let name: String
    var detail: String?
    var note: String?
    /// GitHub and Discord at the far right (the settings page).
    var links = false
    /// A link could not be opened: its name.
    var onLinkFailed: (String) -> Void = { _ in }
    let colors: Palette
    let onBack: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Button(action: onBack) {
                    HStack(spacing: 6) {
                        Image(systemName: "arrow.left")
                            .font(.system(size: 18))
                            .foregroundColor(colors.fg)
                            .frame(width: 28, height: 28)
                        Text(name)
                            .font(.system(size: 13, design: .monospaced))
                            .foregroundColor(colors.dim)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("back from \(name)")
                if let detail {
                    Text(detail)
                        .font(.system(size: 13, design: .monospaced))
                        .foregroundColor(colors.fg)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 8)
                if let note {
                    Text(note)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundColor(colors.dim)
                }
                if links {
                    BrandLinkPair(colors: colors, onFailed: onLinkFailed)
                }
            }
            // As tall as the MAGNET ⇄ HTTP row it replaces, so the bar sits at
            // the same height and the links do not move between screens.
            .frame(minHeight: PageBar.rowHeight)
            Rectangle()
                .fill(mix(colors.rowAlt, colors.dim, 0.35))
                .frame(height: 1)
        }
    }
}

/// Where to report a problem and where to talk; the same on desktop and Android.
enum BrandLinks {
    static let github = URL(string: "https://github.com/danted4/torrenter/issues")!
    /// The danted4 server's permanent invite to #welcome (no expiry).
    static let discord = URL(string: "https://discord.gg/m2DGuDDx3b")!
}

/// A mark (Simple Icons, CC0, a template SVG in the asset catalog) and its
/// name that open `url`: dim, lit with an outline while pressed. The tap area
/// is at least 44 pt tall even though the outline is small.
/// GitHub and Discord side by side: the right end of the main screen's
/// MAGNET ⇄ HTTP row and of the settings page bar, at the same height.
struct BrandLinkPair: View {
    let colors: Palette
    let onFailed: (String) -> Void

    var body: some View {
        // About 12 pt between the marks: their tap areas are full height but
        // only as wide as the outline, so the pair stays tight.
        HStack(spacing: 2) {
            BrandLink(
                mark: "GitHubMark", name: "GitHub", url: BrandLinks.github,
                colors: colors, onFailed: onFailed
            )
            BrandLink(
                mark: "DiscordMark", name: "Discord", url: BrandLinks.discord,
                colors: colors, onFailed: onFailed
            )
        }
    }
}

struct BrandLink: View {
    let mark: String
    let name: String
    let url: URL
    let colors: Palette
    let onFailed: (String) -> Void
    @Environment(\.openURL) private var openURL

    var body: some View {
        Button {
            openURL(url) { accepted in
                if !accepted { onFailed(name) }
            }
        } label: { EmptyView() }
            .buttonStyle(Style(mark: mark, name: name, colors: colors))
            .accessibilityLabel("open \(name)")
    }

    private struct Style: ButtonStyle {
        let mark: String
        let name: String
        let colors: Palette

        func makeBody(configuration: Configuration) -> some View {
            // The mark alone keeps the row lean; the name is the
            // accessibility label.
            let color = configuration.isPressed ? colors.fg : colors.dim
            Image(mark)
                .renderingMode(.template)
                .resizable()
                .frame(width: 18, height: 18)
                .foregroundColor(color)
                .padding(5)
            .overlay(
                RoundedRectangle(cornerRadius: 4)
                    .stroke(configuration.isPressed ? colors.fg : .clear, lineWidth: 1)
            )
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
    }
}

/// The header title, the same as the desktop's: the brand mark and
/// "torrenter" (back to the main screen), then "v1.2.3 · by danted4" small and
/// dim. The version opens its GitHub release and the owner their profile; both
/// light up with an outline while pressed. The small line sits beside the
/// wordmark, centred on it, and drops under it when the row is too narrow.
/// Sizes follow Dynamic Type.
struct TitleLockup: View {
    let parts: TitleParts
    let colors: Palette
    let onHome: () -> Void
    let onLinkFailed: (String) -> Void

    // 20 pt (the desktop's is 24) so the whole title fits on one line from
    // 375 pt up; larger Dynamic Type sizes stack it.
    @ScaledMetric(relativeTo: .title3) private var wordSize: CGFloat = 20
    @ScaledMetric(relativeTo: .caption2) private var smallSize: CGFloat = 11
    private static let markSize: CGFloat = 28
    private static let markGap: CGFloat = 10

    var body: some View {
        // ViewThatFits measures each candidate's ideal width; the stacked one
        // truncates (lineLimit) if even it is too wide.
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .center, spacing: 8) {
                home
                line
            }
            VStack(alignment: .leading, spacing: 0) {
                home
                // Under the wordmark's text, not under the mark.
                line.padding(.leading, Self.markSize + Self.markGap)
            }
        }
    }

    private var home: some View {
        Button(action: onHome) {
            HStack(spacing: Self.markGap) {
                Image("Brand")
                    .resizable()
                    .frame(width: Self.markSize, height: Self.markSize)
                Text(parts.name)
                    .font(.system(size: wordSize, design: .monospaced))
                    .foregroundColor(colors.fg)
                    .lineLimit(1)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("main screen")
    }

    private var line: some View {
        HStack(spacing: 0) {
            TitleLink(
                text: parts.version,
                name: "the release page",
                url: URL(string: parts.releaseUrl),
                size: smallSize,
                colors: colors,
                onFailed: onLinkFailed
            )
            Text(" · by ")
                .font(.system(size: smallSize, design: .monospaced))
                .foregroundColor(colors.dim)
                .lineLimit(1)
            TitleLink(
                text: parts.owner,
                name: "the profile",
                url: URL(string: parts.ownerUrl),
                size: smallSize,
                colors: colors,
                onFailed: onLinkFailed
            )
        }
    }
}

/// One link in the title's small line. The text and its layout stay small;
/// the tap area reaches about 44 pt tall, mostly below the text (above it is
/// the wordmark, the home button), without taking layout space.
private struct TitleLink: View {
    let text: String
    let name: String
    let url: URL?
    let size: CGFloat
    let colors: Palette
    let onFailed: (String) -> Void
    @Environment(\.openURL) private var openURL

    var body: some View {
        Button {
            guard let url else {
                onFailed(name)
                return
            }
            openURL(url) { accepted in
                if !accepted { onFailed(name) }
            }
        } label: { EmptyView() }
            .buttonStyle(Style(text: text, size: size, colors: colors))
            .accessibilityLabel("open \(name), \(text)")
            .accessibilityAddTraits(.isLink)
    }

    private struct Style: ButtonStyle {
        let text: String
        let size: CGFloat
        let colors: Palette

        func makeBody(configuration: Configuration) -> some View {
            Text(text)
                .font(.system(size: size, design: .monospaced))
                .foregroundColor(configuration.isPressed ? colors.fg : colors.dim)
                .lineLimit(1)
                .padding(.horizontal, 2)
                .padding(.vertical, 1)
                .overlay(
                    RoundedRectangle(cornerRadius: 3)
                        .stroke(configuration.isPressed ? colors.fg : .clear, lineWidth: 1)
                )
                // Grow the hit shape, then give the space back to layout.
                .padding(EdgeInsets(top: 6, leading: 4, bottom: 24, trailing: 4))
                .contentShape(Rectangle())
                .padding(EdgeInsets(top: -6, leading: -4, bottom: -24, trailing: -4))
        }
    }
}
