#if os(iOS)
import Foundation
import SwiftUI
import Testing
import UIKit
import ChessCoachKit
@testable import ChessCoachUI

@MainActor
@Suite(.serialized)
struct TempShift {
    @Test func shift() async throws {
        let service = try await CoachService.start(networkPath: netPath, threads: 2, hashMegabytes: 32, humanPlayersFolder: practiceMaiaFolder)
        var o = StretchModel.defaultOptions
        o.limits = SearchLimits(depth: 8, nodes: nil, movetimeMs: nil)
        let learn = LearnModel(progress: LearnProgressStore(url: nil), options: o, explainer: TemplateExplainer(), service: service)
        let lesson = try #require(learn.lessonModel(for: "blunder-check/their-move", step: 2))
        let move = try #require(lesson.move)
        var out: [String] = []
        final class Box { var r: [String: CGRect] = [:] }
        let box = Box()
        struct Tap: ViewModifier {
            let name: String; let box: Box
            func body(content: Content) -> some View {
                content.onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { box.r[name] = $0 }
            }
        }
        func scroll(_ v: UIView?) -> UIScrollView? {
            guard let v else { return nil }
            if let s = v as? UIScrollView { return s }
            for s in v.subviews { if let f = scroll(s) { return f } }
            return nil
        }
        func look(_ name: String, _ view: some View, size: CGSize = CGSize(width: 393, height: 852), act: (() async throws -> Void)? = nil) async throws {
            box.r = [:]
            let root = view.environment(\.chessTheme, .lagoon)
                .environment(\.onBoardFrame, BoardFrameReport { box.r["board"] = $0 })
            let w = UIWindow(frame: CGRect(origin: .zero, size: size))
            let c = UIHostingController(rootView: root)
            w.rootViewController = c
            w.makeKeyAndVisible()
            c.view.frame = w.bounds
            func say(_ when: String) {
                let s = scroll(w)
                out.append("\(name) \(when): size \(s?.contentSize ?? .zero) offset \(s?.contentOffset ?? .zero) inset \(s?.adjustedContentInset ?? .zero) scroll \(s?.frame ?? .zero) safe \(w.safeAreaInsets) " + box.r.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: " "))
            }
            try await Task.sleep(for: .milliseconds(1200))
            say("start")
            if let act {
                try await act()
                try await Task.sleep(for: .milliseconds(1200))
                say("after")
            }
            w.isHidden = true
            w.rootViewController = nil
        }
        // Live: from choosing to judged.
        try await look("live", NavigationStack { LessonScreen(model: lesson) }) {
            move.tap(Square("e1")!); move.tap(Square("g1")!)
            for _ in 0..<400 where move.grade == nil { try await Task.sleep(for: .milliseconds(50)) }
        }
        // The same, already judged, in different surroundings.
        try await look("judged screen", NavigationStack { LessonScreen(model: lesson) })
        try await look("judged screen 402", NavigationStack { LessonScreen(model: lesson) }, size: CGSize(width: 402, height: 874))
        try await look("no stack", LessonScreen(model: lesson))
        try await look("plain scroll, header", ScrollView {
            VStack(spacing: 16) {
                LessonProgressHeader(model: lesson).modifier(Tap(name: "header", box: box))
                LessonMoveView(model: move) {}.modifier(Tap(name: "move", box: box))
            }.padding().modifier(Tap(name: "content", box: box))
        }.themedScreen(.lagoon))
        try await look("plain scroll, header, column", ScrollView {
            VStack(spacing: 16) {
                LessonProgressHeader(model: lesson).modifier(Tap(name: "header", box: box))
                LessonMoveView(model: move) {}.modifier(Tap(name: "move", box: box))
            }.padding().modifier(BoardColumnWidth()).modifier(Tap(name: "content", box: box))
        }.themedScreen(.lagoon))
        try await look("plain scroll, move only", ScrollView {
            LessonMoveView(model: move) {}.modifier(Tap(name: "move", box: box)).padding().modifier(Tap(name: "content", box: box))
        }.themedScreen(.lagoon))
        try await look("no theme", ScrollView {
            LessonMoveView(model: move) {}.modifier(Tap(name: "move", box: box)).padding().modifier(Tap(name: "content", box: box))
        })
        move.showAnswer()
        try await look("answer shown", NavigationStack { LessonScreen(model: lesson) })
        move.showOwnLine()
        let example = try #require(learn.lessonModel(for: "blunder-check/their-move", step: 1))
        try await look("example", NavigationStack { LessonScreen(model: example) }) { for _ in 0..<3 { example.exampleForward() } }
        Issue.record("\(out.joined(separator: " ;; "))")
    }
}
#endif
