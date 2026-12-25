import AppKit
import NotCore
import SwiftUI

/// "Tomorrow 9:00 · Daily".
func scheduleLabel(due: String?, time: UInt32?, repeat rule: String?, today: String) -> String? {
    guard let due else { return nil }
    let date = (try? dueLabel(due: due, dueTime: time, today: today)) ?? due
    return ([date] + [rule.flatMap(repeatLabel)].compactMap { $0 }).joined(separator: " · ")
}

func clockLabel(_ minutes: UInt32) -> String { String(format: "%d:%02d", minutes / 60, minutes % 60) }

func priorityName(_ priority: UInt8) -> String {
    switch priority {
    case 3: "High"
    case 2: "Medium"
    case 1: "Low"
    default: "None"
    }
}

func priorityColor(_ priority: UInt8) -> Color? {
    switch priority {
    case 3: .red
    case 2: .orange
    case 1: .blue
    default: nil
    }
}

/// Quick-add text as typed, plus the recognised words the user chose to keep as plain text.
struct TaskDraft {
    var text = ""
    var dismissed: [String] = []
    /// The public repository shown, and when. The next press publishes it, unless something changed.
    fileprivate var asked: RepoAsk?
    fileprivate var askedAt = Date.distantPast

    mutating func clear() { self = TaskDraft() }

    func isPublishing(_ repo: RepoAsk?) -> Bool { asked != nil && asked == repo }

    /// Whether this press adds it. An issue in a public repository takes two: the first only shows that
    /// anyone can read it (ADR 0048).
    mutating func confirm(_ repo: RepoAsk?) -> Bool {
        guard let repo, repo.public else { return true }
        // The second half of a double press isn't an answer, nor is a held Return.
        if asked == repo { return Date.now.timeIntervalSince(askedAt) >= 0.4 }
        asked = repo
        askedAt = .now
        return false
    }

    /// What would be published changed: it's asked again.
    mutating func reconsider(_ repo: RepoAsk?) {
        if asked != nil, asked != repo { asked = nil }
    }
}

/// Before an issue is published: that anyone can read it, and the button that does it.
struct PublishButton: View {
    var note: String?
    var action: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            if let note { PublicNote(note: note) }
            Button("Publish", action: action).buttonStyle(.borderedProminent).controlSize(.small)
        }
        .fixedSize()
        .transition(.opacity)
    }
}

struct PublicNote: View {
    let note: String

    var body: some View {
        Text(note).font(.callout.weight(.medium)).foregroundStyle(.orange).lineLimit(1)
    }
}

/// A one-line field that tints the words the parser recognised ("tomorrow 9am", "#work", "!1").
/// SwiftUI's `TextField` can't style ranges, so this wraps `NSTextField` and colours its field
/// editor's text while editing; the string itself is never changed.
struct TaskInputField: NSViewRepresentable {
    @Binding var text: String
    var placeholder: String
    var tokens: [ParsedToken]
    var font: NSFont = .preferredFont(forTextStyle: .title3)
    /// Bump to move keyboard focus here.
    var focusRequests = 0
    var onSubmit: () -> Void

    func makeNSView(context: Context) -> NSTextField {
        let field = NSTextField()
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = font
        field.placeholderString = placeholder
        field.delegate = context.coordinator
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.lineBreakMode = .byClipping
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.parent = self
        field.placeholderString = placeholder
        if field.stringValue != text { field.stringValue = text }
        highlight(field)
        if context.coordinator.focusRequests != focusRequests {
            context.coordinator.focusRequests = focusRequests
            DispatchQueue.main.async { field.window?.makeFirstResponder(field) }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    fileprivate func highlight(_ field: NSTextField) {
        guard let editor = field.currentEditor() as? NSTextView, let storage = editor.textStorage else { return }
        let all = NSRange(location: 0, length: storage.length)
        storage.beginEditing()
        storage.removeAttribute(.backgroundColor, range: all)
        storage.addAttribute(.foregroundColor, value: NSColor.labelColor, range: all)
        for token in tokens {
            // Offsets are UTF-16, like NSString's.
            let range = NSRange(location: Int(token.start), length: Int(token.end - token.start))
            guard NSMaxRange(range) <= storage.length else { continue }
            storage.addAttributes([
                .foregroundColor: NSColor.controlAccentColor,
                .backgroundColor: NSColor.controlAccentColor.withAlphaComponent(0.16),
            ], range: range)
        }
        storage.endEditing()
    }

    final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: TaskInputField
        var focusRequests: Int

        init(_ parent: TaskInputField) {
            self.parent = parent
            focusRequests = parent.focusRequests
        }

        func controlTextDidChange(_ note: Notification) {
            guard let field = note.object as? NSTextField else { return }
            parent.text = field.stringValue
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            guard selector == #selector(NSResponder.insertNewline(_:)) else { return false }
            parent.onSubmit()
            return true
        }
    }
}

/// One chip per recognised word; ✕ keeps that word in the title instead. Before an issue is published, that
/// anyone can read it, in the same place.
struct TokenChips: View {
    @Binding var draft: TaskDraft
    let parsed: ParsedTask?
    let repo: RepoAsk?
    let model: AppModel

    var body: some View {
        let tokens = parsed?.tokens ?? []
        let fromList = repo.flatMap { $0.typed ? nil : $0.repo }
        let completions = model.completeRepo(draft.text)
        if !tokens.isEmpty || fromList != nil || !completions.isEmpty {
            ZStack(alignment: .leading) {
                if draft.isPublishing(repo) {
                    PublicNote(note: repo?.note ?? "").transition(.opacity)
                } else {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            ForEach(completions, id: \.name) { found in
                                Button { draft.text = found.query + " " } label: {
                                    chip(GitHubMark(), found.name, tint: .secondary) { EmptyView() }
                                }
                                .buttonStyle(.plain)
                            }
                            if let fromList {
                                chip(GitHubMark(), fromList, tint: .accentColor) {
                                    remove("Take out of \(fromList)") { draft.dismissed.append("@" + fromList) }
                                }
                            }
                            if let parsed { ForEach(tokens, id: \.start) { tokenChip($0, parsed) } }
                            // Without a title there's nothing to say yet.
                            if let repo, let why = repo.noIssue, why != .title {
                                Text(repo.note).font(.callout).foregroundStyle(.secondary)
                            }
                        }
                    }
                    .transition(.opacity)
                }
            }
            .frame(minHeight: 24)
            .animation(.easeOut(duration: 0.16), value: draft.isPublishing(repo))
        }
    }

    @ViewBuilder
    private func tokenChip(_ token: ParsedToken, _ parsed: ParsedTask) -> some View {
        let dismiss = remove("Keep “\(token.text)” as text") { draft.dismissed.append(token.text) }
        if token.kind == .repo {
            chip(GitHubMark(), parsed.repo ?? token.text, tint: .accentColor) { dismiss }
        } else {
            let (icon, label) = describe(token, parsed)
            let tint = token.kind == .priority ? priorityColor(parsed.priority) ?? .accentColor : .accentColor
            chip(Image(systemName: icon), label, tint: tint) { dismiss }
        }
    }

    private func remove(_ help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: "xmark").imageScale(.small) }
            .buttonStyle(.plain)
            .help(help)
    }

    private func chip(_ icon: some View, _ label: String, tint: Color, @ViewBuilder trailing: () -> some View) -> some View {
        HStack(spacing: 4) {
            icon
            Text(label)
            trailing()
        }
        .font(.callout)
        .foregroundStyle(tint)
        .padding(.horizontal, 9)
        .padding(.vertical, 3)
        .background(tint.opacity(0.14), in: .capsule)
    }

    private func describe(_ token: ParsedToken, _ parsed: ParsedTask) -> (String, String) {
        switch token.kind {
        case .date: ("calendar", scheduleLabel(due: parsed.start, time: nil, repeat: nil, today: model.today) ?? token.text)
        case .deadline: ("hourglass", "Due " + (scheduleLabel(due: parsed.deadline, time: nil, repeat: nil, today: model.today) ?? token.text))
        case .time: ("clock", parsed.time.map(clockLabel) ?? token.text)
        case .repeat: ("repeat", parsed.repeat.flatMap(repeatLabel) ?? token.text)
        case .someday: ("cloud", "Someday")
        case .priority: ("flag.fill", "\(priorityName(parsed.priority)) priority")
        case .repo: ("number", token.text)
        case .tag: ("number", token.text.trimmingCharacters(in: CharacterSet(charactersIn: "#")).lowercased())
        }
    }
}
