"""Colours of the piece set in each of the app's looks. The board colours
live in apple/ChessCoachKit/Sources/ChessCoachUI/Theme.swift."""

PALETTES = {
    "grape": dict(
        W=dict(fill="#FFF8EC", shade="#F0D6AE", outline="#1D1636", hi="#FFFFFF", accent="#FF6B4A"),
        B=dict(fill="#2E2356", shade="#211943", outline="#120C24", hi="#8A78D6", accent="#FFC23D"),
    ),
    "pop": dict(
        W=dict(fill="#FFFFFF", shade="#E4E0F0", outline="#1E1B2E", hi="#FFFFFF", accent="#3D5AFE"),
        B=dict(fill="#2B2D42", shade="#1D1E30", outline="#0F1020", hi="#6E7196", accent="#FFD23F"),
    ),
    "lagoon": dict(
        W=dict(fill="#FFFDF7", shade="#EADCC4", outline="#0E3B43", hi="#FFFFFF", accent="#FF5D73"),
        B=dict(fill="#17485A", shade="#103545", outline="#08242B", hi="#4F8CA0", accent="#FFC857"),
    ),
}
