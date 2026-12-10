//! The agent feed (packages/ui's `AgentFeed`, #309): the components an agent session is shown
//! with, on the design system alone (13 §6). Messages, traces and cards are plain values; the feed
//! itself is GPUI's `list` (D76), and the composer types into the design system's `TextInput`.
//!
//! Icons are glyphs standing in for Swift's SF Symbols, as the design system's are, until the app
//! has icons.

pub mod agent_message;
pub mod checklist;
pub mod feed;
pub mod feed_composer;
pub mod gallery;
pub mod review_card;
pub mod shimmer;
pub mod trace;
pub mod user_message;

pub use agent_message::{AgentBadge, AgentIdentity, AgentMessage};
pub use checklist::{Checklist, ChecklistItem, ChecklistState};
pub use feed::Feed;
pub use feed_composer::{FeedComposer, FeedComposerEvent, StopButton};
pub use gallery::AgentFeedGallery;
pub use review_card::ReviewCard;
pub use shimmer::Shimmer;
pub use trace::{Trace, TraceDetail, TraceDisclosure, TraceLine, TraceStatus};
pub use user_message::{ContextChip, FeedMarker, StatusChip, UserMessage, UserNote};
