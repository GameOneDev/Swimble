import Foundation
import AppKit
import UniformTypeIdentifiers

/// Install entry points: Plugins ▸ Install Plugin…, the Plugins settings tab
/// and dropping a `.mumble_plugin` onto a server window. Installing extracts
/// and validates off the main thread (Rust), then enables the plugin, which
/// shows the trust sheet in the window the flow started from.
@MainActor
enum PluginInstallFlow {
    static let fileExtensions = ["mumble_plugin", "dylib"]

    static func isInstallable(_ url: URL) -> Bool {
        url.isFileURL && fileExtensions.contains(url.pathExtension.lowercased())
    }

    static var contentTypes: [UTType] {
        fileExtensions.compactMap { UTType(filenameExtension: $0) }
    }

    static func presentOpenPanel(origin: PluginUIOrigin) {
        let panel = NSOpenPanel()
        panel.title = "Install Plugin"
        panel.prompt = "Install"
        panel.message = "Choose a Mumble plugin bundle (.mumble_plugin) or a macOS plugin library (.dylib). " + PluginCenter.privilegeNotice
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        let types = contentTypes
        if !types.isEmpty { panel.allowedContentTypes = types }
        guard panel.runModal() == .OK else { return }
        install(urls: panel.urls, origin: origin)
    }

    static func install(urls: [URL], origin: PluginUIOrigin) {
        let installable = urls.filter(isInstallable)
        guard !installable.isEmpty else { return }
        Task { @MainActor in
            for url in installable { await PluginCenter.shared.install(url: url, origin: origin) }
        }
    }

    /// Drop handler for server windows. Returns false for anything that is not a plugin.
    static func handleDrop(_ urls: [URL]) -> Bool {
        let installable = urls.filter(isInstallable)
        guard !installable.isEmpty, PluginCenter.shared.isAvailable else { return false }
        install(urls: installable, origin: .mainWindow)
        return true
    }

    /// Open the Settings window on the Plugins tab (or a plugin's page).
    static func openSettings(store: MumbleStore?, tab: SettingsTab = .plugins) {
        store?.selectedSettingsTab = tab
        NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
    }
}
