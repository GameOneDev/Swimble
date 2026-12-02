import XCTest
@testable import Swimble

/// `sui/1` JSON → node decoding, event JSON and the menu/decoration models
/// (rust-core/include/sui-1.md).
final class SUIDecodingTests: XCTestCase {
    private let settingsExample = #"""
    { "v": "sui/1", "root": { "type": "form", "children": [
      { "type": "section", "title": "Playback", "children": [
        { "type": "toggle", "id": "autoplay", "label": "Play clips automatically", "value": true },
        { "type": "slider", "id": "gain", "label": "Volume", "min": 0, "max": 1, "step": 0.05, "value": 0.8 },
        { "type": "picker", "id": "quality", "label": "Quality", "style": "segmented",
          "options": [ { "value": "low", "label": "Low" }, { "value": "high", "label": "High" } ], "value": "high" }
      ]},
      { "type": "section", "title": "About", "children": [
        { "type": "markdown", "text": "Made by **Example**. [Website](https://example.org)" }
      ]}
    ]}}
    """#

    private let hudExample = #"""
    { "v": "sui/1", "root": { "type": "hstack", "children": [
      { "type": "button", "id": "share", "label": "Share Screen", "symbol": "rectangle.on.rectangle", "style": "glass" },
      { "type": "badge", "id": "viewers", "text": "3", "symbol": "eye" }
    ]}}
    """#

    // MARK: Documents

    func testDecodesSpecSettingsExample() throws {
        let document = try XCTUnwrap(SUIDocument.parse(settingsExample))
        XCTAssertEqual(document.root.kind, .form)
        XCTAssertEqual(document.root.children.map(\.kind), [.section, .section])

        let playback = document.root.children[0]
        XCTAssertEqual(playback.string("title"), "Playback")
        XCTAssertEqual(playback.children.map(\.kind), [.toggle, .slider, .picker])

        let toggle = playback.children[0]
        XCTAssertEqual(toggle.nodeId, "autoplay")
        XCTAssertEqual(toggle.id, "autoplay")
        XCTAssertEqual(toggle.string("label"), "Play clips automatically")
        XCTAssertEqual(toggle.bool("value"), true)
        XCTAssertTrue(toggle.kind.isInteractive)

        let slider = playback.children[1]
        XCTAssertEqual(slider.numericRange, 0...1)
        XCTAssertEqual(slider.step, 0.05)
        XCTAssertEqual(slider.number("value"), 0.8)

        let picker = playback.children[2]
        XCTAssertEqual(picker.string("style"), "segmented")
        XCTAssertEqual(picker.options, [SUIOption(value: .string("low"), label: "Low"), SUIOption(value: .string("high"), label: "High")])
        XCTAssertEqual(picker["value"], .string("high"))

        let markdown = document.root.children[1].children[0]
        XCTAssertEqual(markdown.kind, .markdown)
        XCTAssertEqual(markdown.string("text"), "Made by **Example**. [Website](https://example.org)")
    }

    func testDecodesSpecHudExample() throws {
        let document = try XCTUnwrap(SUIDocument.parse(hudExample))
        XCTAssertEqual(document.root.kind, .hstack)
        let button = document.root.children[0]
        XCTAssertEqual(button.kind, .button)
        XCTAssertEqual(button.string("symbol"), "rectangle.on.rectangle")
        XCTAssertEqual(button.string("style"), "glass")
        let badge = document.root.children[1]
        XCTAssertEqual(badge.kind, .badge)
        XCTAssertEqual(badge.string("text"), "3")
        XCTAssertFalse(badge.kind.isInteractive)
    }

    func testEveryNodeTypeMapsToItsKind() {
        let types = ["vstack", "hstack", "zstack", "scroll", "form", "list", "section", "menu", "spacer", "divider",
                     "label", "markdown", "image", "badge", "progress", "link", "video",
                     "button", "toggle", "picker", "slider", "stepper", "text_field", "secure_field"]
        for type in types {
            let node = SUINode.decode(.object(["type": .string(type)]))
            XCTAssertNotNil(node, type)
            XCTAssertNotEqual(node?.kind, .unknown, type)
            XCTAssertEqual(node?.kind.rawValue, type)
        }
        XCTAssertEqual(SUINode.decode(.object(["type": .string("text_field")]))?.kind, .textField)
        XCTAssertEqual(SUINode.decode(.object(["type": .string("secure_field")]))?.kind, .secureField)
    }

    func testUnknownNodesAndFieldsAreTolerated() throws {
        let json = #"{"v":"sui/1","root":{"type":"vstack","future":1,"children":[{"type":"hologram","id":"h","children":[{"type":"label","text":"inside"}]},{"type":"label","text":"after","sparkle":true}]}}"#
        let document = try XCTUnwrap(SUIDocument.parse(json))
        XCTAssertEqual(document.root.children.count, 2)
        let unknown = document.root.children[0]
        XCTAssertEqual(unknown.kind, .unknown)
        XCTAssertEqual(unknown.type, "hologram")
        XCTAssertEqual(unknown.children.first?.string("text"), "inside", "unknown nodes keep their subtree")
        XCTAssertEqual(document.root["future"], .number(1))
        XCTAssertEqual(document.root.children[1].bool("sparkle"), true)
    }

    func testMalformedChildrenAreSkipped() throws {
        let json = #"{"v":"sui/1","root":{"type":"vstack","children":[42,{"text":"no type"},{"type":"divider"},"x"]}}"#
        let document = try XCTUnwrap(SUIDocument.parse(json))
        XCTAssertEqual(document.root.children.map(\.kind), [.divider])
    }

    func testRejectsOtherVersionsAndMissingRoot() {
        XCTAssertNil(SUIDocument.parse(#"{"v":"sui/2","root":{"type":"vstack"}}"#))
        XCTAssertNil(SUIDocument.parse(#"{"v":"sui/1"}"#))
        XCTAssertNil(SUIDocument.parse(#"{"v":"sui/1","root":{"children":[]}}"#))
        XCTAssertNil(SUIDocument.parse("not json"))
        XCTAssertNil(SUIDocument.parse(""))
    }

    func testNodesWithoutIdGetUniquePathIdentities() throws {
        let json = #"{"v":"sui/1","root":{"type":"vstack","children":[{"type":"divider"},{"type":"hstack","children":[{"type":"divider"},{"type":"label","id":"named","text":"x"}]}]}}"#
        let document = try XCTUnwrap(SUIDocument.parse(json))
        let first = document.root.children[0]
        let nested = document.root.children[1].children[0]
        XCTAssertNil(first.nodeId)
        XCTAssertEqual(first.path, "0.0")
        XCTAssertEqual(nested.path, "0.1.0")
        XCTAssertNotEqual(first.id, nested.id)
        XCTAssertEqual(document.root.children[1].children[1].id, "named")
        XCTAssertNotEqual(first.id, "0.0", "path identities cannot collide with plugin ids")
        XCTAssertEqual(document.root.find(id: "named")?.string("text"), "x")
        XCTAssertEqual(Set(document.root.nodesById.keys), ["named"])
    }

    func testEmptyIdIsTreatedAsMissing() {
        let node = SUINode.decode(.object(["type": .string("label"), "id": .string(""), "text": .string("t")]))
        XCTAssertNil(node?.nodeId)
    }

    func testVideoSurfaceAndAspect() throws {
        let json = #"{"v":"sui/1","root":{"type":"hstack","children":[{"type":"video","id":"t1","surface_id":3,"aspect":"16:9","fit":"fill"},{"type":"video","surface_id":4,"aspect":1.5},{"type":"video","surface_id":-1},{"type":"video","surface_id":"7"}]}}"#
        let tiles = try XCTUnwrap(SUIDocument.parse(json)).root.children
        XCTAssertEqual(tiles[0].surfaceId, 3)
        XCTAssertEqual(try XCTUnwrap(tiles[0].aspectRatio), 16.0 / 9.0, accuracy: 1e-9)
        XCTAssertEqual(tiles[0].string("fit"), "fill")
        XCTAssertEqual(tiles[1].surfaceId, 4)
        XCTAssertEqual(tiles[1].aspectRatio, 1.5)
        XCTAssertNil(tiles[2].surfaceId)
        XCTAssertNil(tiles[3].surfaceId, "surface_id must be an integer")
    }

    func testNumericRangeIsAlwaysValid() {
        let inverted = SUINode(type: "slider", nodeId: "s", props: ["min": .number(5), "max": .number(1), "value": .number(3)])
        XCTAssertEqual(inverted.numericRange, 5...6)
        let missing = SUINode(type: "stepper", nodeId: "s")
        XCTAssertEqual(missing.numericRange, 0...1)
        XCTAssertNil(SUINode(type: "slider", props: ["step": .number(0)]).step)
        XCTAssertNil(SUINode(type: "slider", props: ["step": .number(-1)]).step)
    }

    func testProgressAndOverlayFields() throws {
        let json = #"{"v":"sui/1","placement":"bottom","conn":2,"root":{"type":"progress","label":"Uploading","value":0.25,"total":2}}"#
        let document = try XCTUnwrap(SUIDocument.parse(json))
        XCTAssertEqual(document.placement, "bottom")
        XCTAssertEqual(document.conn, 2)
        XCTAssertEqual(document.root.number("value"), 0.25)
        XCTAssertEqual(document.root.number("total"), 2)
        XCTAssertNil(SUIDocument.parse(#"{"v":"sui/1","root":{"type":"progress"}}"#)?.root.number("value"), "absent value = indeterminate")
    }

    // MARK: Events

    private func decodeEvent(_ json: String) throws -> [String: Any] {
        try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])
    }

    func testEventJSONMatchesHostShape() throws {
        let json = SUIEvent.json(slot: "user_menu", node: "kick", action: SUIEvent.click,
                                 context: SUIEvent.context(conn: 0, session: 17))
        let event = try decodeEvent(json)
        XCTAssertEqual(Set(event.keys), ["slot", "node", "action", "value", "context"])
        XCTAssertEqual(event["slot"] as? String, "user_menu")
        XCTAssertEqual(event["node"] as? String, "kick")
        XCTAssertEqual(event["action"] as? String, "click")
        XCTAssertTrue(event["value"] is NSNull)
        let context = try XCTUnwrap(event["context"] as? [String: Any])
        XCTAssertEqual(context["conn"] as? Int, 0)
        XCTAssertEqual(context["session"] as? Int, 17)
        // The host requires an integer `context.conn` (`as_i64`): never "0.0".
        XCTAssertTrue(json.contains(#""conn":0"#), json)
        XCTAssertTrue(json.contains(#""session":17"#), json)
    }

    func testEventValuesKeepTheirTypes() throws {
        let change = try decodeEvent(SUIEvent.json(slot: "hud:3", node: "gain", action: SUIEvent.change, value: .number(0.25)))
        XCTAssertEqual(change["value"] as? Double, 0.25)
        XCTAssertEqual((change["context"] as? [String: Any])?.isEmpty, true)

        let toggle = SUIEvent.json(slot: "settings", node: "autoplay", action: SUIEvent.change, value: .bool(false))
        XCTAssertTrue(toggle.contains(#""value":false"#), toggle)

        let submit = try decodeEvent(SUIEvent.json(slot: "window:main", node: "name", action: SUIEvent.submit, value: .string("a/b \"c\"")))
        XCTAssertEqual(submit["value"] as? String, "a/b \"c\"")

        let picker = try decodeEvent(SUIEvent.json(slot: "settings", node: "quality", action: SUIEvent.change, value: .number(2)))
        XCTAssertEqual(picker["value"] as? Int, 2)
    }

    func testEventContextHelpers() {
        XCTAssertEqual(SUIEvent.context(conn: nil), [:])
        XCTAssertEqual(SUIEvent.context(conn: 4, channel: 9), ["conn": .number(4), "channel": .number(9)])
        XCTAssertEqual(SUIEvent.context(conn: 1, session: 2, target: 2), ["conn": .number(1), "session": .number(2), "for": .number(2)])
    }

    // MARK: Menu slots

    func testMenuSlotsRenderOnlyMenuNodes() throws {
        let json = #"{"v":"sui/1","root":{"type":"vstack","children":[{"type":"button","id":"wave","label":"Wave","symbol":"hand.wave"},{"type":"slider","id":"s","min":0,"max":1,"value":0},{"type":"section","children":[{"type":"toggle","id":"on","label":"Greet","value":true,"disabled":true}]},{"type":"divider"},{"type":"label","text":"Info"},{"type":"button","id":"kick","label":"Kick","role":"destructive"},{"type":"badge","text":"x"}]}}"#
        let items = PluginMenuItem.items(from: try XCTUnwrap(SUIDocument.parse(json)).root)
        XCTAssertEqual(items.count, 5)
        XCTAssertEqual(items[0], .button(id: "wave", label: "Wave", symbol: "hand.wave", destructive: false, disabled: false))
        XCTAssertEqual(items[1], .toggle(id: "on", label: "Greet", isOn: true, disabled: true))
        guard case .divider = items[2] else { return XCTFail("expected divider, got \(items[2])") }
        guard case .label(_, "Info", nil) = items[3] else { return XCTFail("expected label, got \(items[3])") }
        XCTAssertEqual(items[4], .button(id: "kick", label: "Kick", symbol: nil, destructive: true, disabled: false))
    }

    func testMenuRootBecomesSubmenu() throws {
        let json = #"{"v":"sui/1","root":{"type":"menu","label":"Hello Swimble","symbol":"hand.wave","children":[{"type":"button","id":"open_window","label":"Open"},{"type":"divider"},{"type":"menu","label":"More","children":[{"type":"button","id":"deep","label":"Deep"}]}]}}"#
        let items = PluginMenuItem.items(from: try XCTUnwrap(SUIDocument.parse(json)).root)
        XCTAssertEqual(items.count, 1)
        guard case .submenu(_, let label, let symbol, let children) = items[0] else { return XCTFail("expected submenu") }
        XCTAssertEqual(label, "Hello Swimble")
        XCTAssertEqual(symbol, "hand.wave")
        XCTAssertEqual(children.count, 3)
        guard case .submenu(_, "More", nil, let nested) = children[2] else { return XCTFail("expected nested submenu") }
        XCTAssertEqual(nested, [.button(id: "deep", label: "Deep", symbol: nil, destructive: false, disabled: false)])
    }

    func testMenuButtonsWithoutIdAreDropped() {
        let node = SUINode(type: "vstack", children: [SUINode(type: "button", props: ["label": .string("No id")], path: "0.0")])
        XCTAssertTrue(PluginMenuItem.items(from: node).isEmpty)
    }

    // MARK: Decorations and overlay

    func testDecorationsMatchTargetAndConnection() throws {
        let json = #"{"v":"sui/1","root":{"type":"vstack","children":[{"type":"badge","for":0,"conn":3,"text":"hi"},{"type":"image","for":17,"conn":3,"symbol":"star.fill"},{"type":"image","for":17,"conn":4,"symbol":"moon"},{"type":"label","for":17,"text":"any conn"},{"type":"label","text":"no target"}]}}"#
        let document = try XCTUnwrap(SUIDocument.parse(json))
        XCTAssertEqual(SUIDecorations.nodes(in: document, conn: 3, target: 0).map { $0.string("text") }, ["hi"])
        XCTAssertEqual(SUIDecorations.nodes(in: document, conn: 3, target: 17).map(\.kind), [.image, .label])
        XCTAssertEqual(SUIDecorations.nodes(in: document, conn: 3, target: 17).first?.string("symbol"), "star.fill")
        XCTAssertEqual(SUIDecorations.nodes(in: document, conn: 4, target: 17).first?.string("symbol"), "moon")
        XCTAssertEqual(SUIDecorations.nodes(in: document, conn: nil, target: 17).map { $0.string("text") }, ["any conn"])
        XCTAssertTrue(SUIDecorations.nodes(in: document, conn: 3, target: 99).isEmpty)
    }

    func testOverlayPlacementMatching() throws {
        let top = try XCTUnwrap(SUIDocument.parse(#"{"v":"sui/1","root":{"type":"hstack"}}"#))
        let bottomConn2 = try XCTUnwrap(SUIDocument.parse(#"{"v":"sui/1","placement":"bottom","conn":2,"root":{"type":"hstack"}}"#))
        XCTAssertTrue(SUIDecorations.overlayMatches(top, conn: nil, placement: "top"), "top is the default placement")
        XCTAssertFalse(SUIDecorations.overlayMatches(top, conn: 1, placement: "bottom"))
        XCTAssertTrue(SUIDecorations.overlayMatches(bottomConn2, conn: 2, placement: "bottom"))
        XCTAssertFalse(SUIDecorations.overlayMatches(bottomConn2, conn: 1, placement: "bottom"))
        XCTAssertFalse(SUIDecorations.overlayMatches(bottomConn2, conn: nil, placement: "bottom"))
    }

    // MARK: Cache and local state

    @MainActor
    func testDocumentCacheReturnsSameParse() {
        let cache = SUIDocumentCache()
        XCTAssertEqual(cache.document(hudExample), SUIDocument.parse(hudExample))
        XCTAssertEqual(cache.document(hudExample), cache.document(for: UiTree(slot: "hud:1", json: hudExample)))
        XCTAssertNil(cache.document("{}"))
        XCTAssertNil(cache.document("{}"), "failures are cached too")
    }

    @MainActor
    func testControlStateIsOptimisticUntilTheTreeChanges() {
        let state = SUIControlState()
        let toggle = SUINode(type: "toggle", nodeId: "t", props: ["value": .bool(true)])
        XCTAssertEqual(state.value(for: toggle), .bool(true))
        state.set(.bool(false), for: toggle)
        XCTAssertEqual(state.value(for: toggle), .bool(false), "the user's change shows immediately")
        state.treeChanged()
        XCTAssertEqual(state.value(for: toggle), .bool(true), "a new tree confirms or reverts it")

        let slider = SUINode(type: "slider", nodeId: "s", props: ["value": .number(0.2)])
        state.set(.number(0.7), for: slider)
        state.dragging.insert("s")
        state.treeChanged()
        XCTAssertEqual(state.value(for: slider), .number(0.7), "a slider being dragged keeps its value")
    }

    @MainActor
    func testTextDraftsSurviveUnrelatedUpdates() {
        let state = SUIControlState()
        let field = SUINode(type: "text_field", nodeId: "f", props: ["value": .string("old")])
        XCTAssertEqual(state.draft(for: field), "old")
        state.setDraft("typing", for: field)
        state.treeChanged()
        XCTAssertEqual(state.draft(for: field), "typing")
        let updated = SUINode(type: "text_field", nodeId: "f", props: ["value": .string("from plugin")])
        XCTAssertEqual(state.draft(for: updated), "from plugin", "a new value from the plugin replaces the draft")
    }
}
