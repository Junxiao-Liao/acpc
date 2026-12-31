use acpc_protocol::orchestration::{BoardPost, BoardPosts, USER_ON_BOARD};
use serde_json::{Map, Value, json};

use super::BoardSeat;
use super::delivery::PUSHED_POSTS_PER_RUN;
use crate::orchestration::policy::DelegationChannel;
use crate::orchestration::tool_copy::delegation_tool_copy;
use crate::orchestration::transport::tool_definitions::param_description;
use crate::prompts;

const PUSHED_POST: (&str, &str) = ("boards/pushed_post.md", prompts::BOARD_PUSHED_POST);
const PUSHED_POST_OF_USER: (&str, &str) = (
    "boards/pushed_post_of_user.md",
    prompts::BOARD_PUSHED_POST_OF_USER,
);

pub(crate) fn instructions_for_member(
    seat: &BoardSeat,
    channel: DelegationChannel,
    command: &str,
) -> anyhow::Result<String> {
    let channel_rules = match channel {
        DelegationChannel::Mcp => {
            prompts::render_static("boards/member_with_mcp.md", prompts::BOARD_MEMBER_WITH_MCP)
        }
        DelegationChannel::Ipc => prompts::render(
            "boards/member_with_shell.md",
            prompts::BOARD_MEMBER_WITH_SHELL,
            &[("command", command)],
        ),
        DelegationChannel::Fallback => prompts::render_static(
            "boards/member_with_text.md",
            prompts::BOARD_MEMBER_WITH_TEXT,
        ),
    }?;
    prompts::render(
        "boards/member.md",
        prompts::BOARD_MEMBER,
        &[
            ("board", &seat.board),
            ("name", &seat.member),
            ("channel_rules", &channel_rules),
        ],
    )
}

pub(crate) fn board_argument_rule(channel: DelegationChannel) -> anyhow::Result<Option<String>> {
    let (source, template) = match channel {
        DelegationChannel::Mcp => return Ok(None),
        DelegationChannel::Ipc => (
            "boards/argument_with_shell.md",
            prompts::BOARD_ARGUMENT_WITH_SHELL,
        ),
        DelegationChannel::Fallback => (
            "boards/argument_with_text.md",
            prompts::BOARD_ARGUMENT_WITH_TEXT,
        ),
    };
    let delegate = delegation_tool_copy()?.delegate;
    let rule = param_description(&delegate, "board");
    prompts::render(source, template, &[("rule", rule)]).map(Some)
}

pub(crate) fn board_opened(board: &str) -> anyhow::Result<String> {
    prompts::render(
        "boards/opened.md",
        prompts::BOARD_OPENED,
        &[("board", board)],
    )
}

pub(crate) fn swarm_prompt(board: &str, task: &str) -> anyhow::Result<String> {
    prompts::render(
        "boards/swarm.md",
        prompts::BOARD_SWARM,
        &[("board", board), ("task", task)],
    )
}

pub(super) fn pushed_post(
    board: &str,
    post: &BoardPost,
    others_unread: usize,
) -> anyhow::Result<String> {
    let (source, template) = if post.from == USER_ON_BOARD {
        PUSHED_POST_OF_USER
    } else {
        PUSHED_POST
    };
    let mut shown = shown_post(post);
    shown.insert("board".to_owned(), json!(board));
    show_unread(&mut shown, others_unread);
    prompts::render(
        source,
        template,
        &[("post", &Value::Object(shown).to_string())],
    )
}

pub(super) fn show_unread(shown: &mut Map<String, Value>, unread: usize) {
    if unread > 0 {
        shown.insert("unread".to_owned(), json!(unread));
    }
}

pub(super) fn push_limit_reached() -> anyhow::Result<String> {
    prompts::render(
        "boards/push_limit.md",
        prompts::BOARD_PUSH_LIMIT,
        &[("limit", &PUSHED_POSTS_PER_RUN.to_string())],
    )
}

pub(super) fn new_posts_section(items: &[String]) -> anyhow::Result<String> {
    prompts::render(
        "boards/join_posts_section.md",
        prompts::BOARD_JOIN_POSTS_SECTION,
        &[("items", &items.join("\n"))],
    )
}

pub(super) fn shown_posts(read: &BoardPosts) -> Map<String, Value> {
    let posts: Vec<Value> = read
        .posts
        .iter()
        .map(|post| Value::Object(shown_post(post)))
        .collect();
    let mut shown = Map::new();
    if !posts.is_empty() {
        shown.insert("posts".to_owned(), Value::Array(posts));
    }
    if read.more > 0 {
        shown.insert("more".to_owned(), json!(read.more));
    }
    shown
}

fn shown_post(post: &BoardPost) -> Map<String, Value> {
    let mut shown = Map::new();
    shown.insert("number".to_owned(), json!(post.number));
    shown.insert("from".to_owned(), json!(post.from));
    if !post.to.is_empty() {
        shown.insert("to".to_owned(), json!(post.to));
    }
    shown.insert("text".to_owned(), json!(post.text));
    shown
}
