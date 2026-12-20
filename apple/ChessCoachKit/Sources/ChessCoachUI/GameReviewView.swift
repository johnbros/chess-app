import SwiftUI
import ChessCoachKit

/// A finished game's review, for any `GameReview`: a header (the result, how
/// the game went), the summary, then the moments to look at. On iPhone each
/// moment opens on its own screen; on a Mac it sits beside the list.
///
/// Push it inside a `NavigationStack`: the moments open with
/// `navigationDestination`.
public struct GameReviewView<Header: View>: View {
    @Bindable var model: ReviewModel
    /// The side the player had: boards are drawn from it.
    let player: Side
    /// For trying a moment's position again; nil hides that button.
    let service: CoachService?
    let header: Header
    @State private var opened: KeyMoment?
    /// The whole game is open, move by move.
    @State private var wholeGame = false
    /// Where the whole game opens: a move picked on the chart, else the start.
    @State private var startAt = 0
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    public init(model: ReviewModel, player: Side, service: CoachService?, @ViewBuilder header: () -> Header) {
        self.model = model
        self.player = player
        self.service = service
        self.header = header()
    }

    public var body: some View {
        Group {
            #if os(macOS)
            HStack(spacing: 0) {
                list.frame(width: 380)
                Divider()
                detail
            }
            #else
            list.navigationDestination(item: $opened) { moment in
                MomentPage(model: model, moment: moment, player: player, service: service)
            }
            .navigationDestination(isPresented: $wholeGame) {
                if let review = model.review {
                    GameMovesView(model: model, review: review, flipped: player == .black, startAt: startAt)
                        .id(startAt)
                }
            }
            #endif
        }
        .onChange(of: showsNotation, initial: true) {
            model.setUsesNotation(showsNotation)
        }
    }

    private var list: some View {
        List {
            header.row()
            if let review = model.review {
                GameSummaryView(review: review, onPickMove: { index in
                    #if os(macOS)
                    model.selectedMomentID = nil
                    #endif
                    startAt = index
                    wholeGame = true
                }).card().row()
                Text(model.moments.isEmpty ? "No big mistakes in this game. Nice!" : "Moments to look at")
                    .font(theme.titleFont(.title3))
                    .padding(.top, 8)
                    .row()
                ForEach(model.moments) { moment in
                    Button {
                        #if os(macOS)
                        wholeGame = false
                        model.selectedMomentID = moment.id
                        #else
                        opened = moment
                        #endif
                    } label: {
                        MomentRow(moment: moment, isSelected: isSelected(moment))
                    }
                    .buttonStyle(.plain)
                    .row()
                }
                if !review.moves.isEmpty {
                    Button {
                        #if os(macOS)
                        model.selectedMomentID = nil
                        #endif
                        startAt = 0
                        wholeGame = true
                    } label: {
                        WholeGameRow(isSelected: isWholeGameSelected)
                    }
                    .buttonStyle(.plain)
                    .row()
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .environment(\.defaultMinListRowHeight, 0)
        .themedScreen(theme)
    }

    private func isSelected(_ moment: KeyMoment) -> Bool {
        #if os(macOS)
        return model.selectedMomentID == moment.id
        #else
        return false
        #endif
    }

    private var isWholeGameSelected: Bool {
        #if os(macOS)
        return wholeGame && model.selectedMoment == nil
        #else
        return false
        #endif
    }

    @ViewBuilder
    private var detail: some View {
        if wholeGame, model.selectedMoment == nil, let review = model.review {
            GameMovesView(model: model, review: review, flipped: player == .black, startAt: startAt)
                .id(startAt)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let moment = model.selectedMoment {
            MomentPage(model: model, moment: moment, player: player, service: service)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ContentUnavailableView(
                "Pick a moment",
                systemImage: "checkerboard.rectangle",
                description: Text("Pick one of the moments to see what happened.")
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .themedScreen(theme)
        }
    }
}

/// One moment of a review, reading its explanation from the model so it
/// shows as soon as it is written.
struct MomentPage: View {
    let model: ReviewModel
    let moment: KeyMoment
    let player: Side
    let service: CoachService?

    var body: some View {
        MomentDetailView(
            moment: moment,
            explanation: model.explanation(for: moment),
            service: service,
            flipped: player == .black,
            known: model.judgements(at: moment.fenBefore)
        )
        #if os(iOS)
        .navigationTitle("Key moment")
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }
}
