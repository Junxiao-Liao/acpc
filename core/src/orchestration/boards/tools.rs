use acpc_protocol::orchestration::BOARD_POST_LIMIT_BYTES;
use serde_json::{Value, json};

use crate::orchestration::tool_copy::{post_copy, read_board_copy, server_instructions};
use crate::orchestration::tool_definitions::{changing_nothing, param_description};

pub(crate) fn board_server_instructions() -> anyhow::Result<String> {
    server_instructions(post_copy()?)
}

pub(crate) fn board_tool_definitions() -> anyhow::Result<Vec<Value>> {
    let post = post_copy()?;
    let read = read_board_copy()?;
    let tools = [
        json!({
            "name":post.tool.name,
            "description":post.tool.description,
            "inputSchema":{
                "type":"object",
                "properties":{
                    "text":{"type":"string","minLength":1,"maxLength":BOARD_POST_LIMIT_BYTES,"description":param_description(&post, "text")},
                    "to":{"type":"array","items":{"type":"string","minLength":1},"description":param_description(&post, "to")}
                },
                "required":["text"],
                "additionalProperties":false
            }
        }),
        json!({
            "name":read.tool.name,
            "description":read.tool.description,
            "inputSchema":{
                "type":"object",
                "properties":{"after":{"type":"integer","minimum":0,"description":param_description(&read, "after")}},
                "additionalProperties":false
            }
        }),
    ];
    Ok(tools.into_iter().map(changing_nothing).collect())
}
