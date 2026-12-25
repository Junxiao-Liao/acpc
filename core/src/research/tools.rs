use acpc_protocol::orchestration::{
    NO_WEB_ACCESS_LIMIT_BYTES, RESEARCH_EXCERPT_LIMIT_BYTES, RESEARCH_QUESTION_LIMIT_BYTES,
    RESEARCH_REPORT_LIMIT_BYTES, RESEARCH_TITLE_LIMIT_BYTES, RESEARCH_URL_LIMIT_BYTES,
};
use serde_json::{Value, json};

use super::seat::{ResearchRole, ResearchSeat};
use crate::orchestration::tool_copy::{
    ToolCopy, publish_report_copy, save_passage_copy, server_instructions, set_plan_copy,
};
use crate::orchestration::tool_definitions::param_description;

pub(crate) fn research_server_instructions() -> anyhow::Result<String> {
    server_instructions(save_passage_copy()?)
}

pub(crate) fn research_tool_definitions(seat: &ResearchSeat) -> anyhow::Result<Vec<Value>> {
    let save_passage = save_passage_definition(&save_passage_copy()?);
    let tools = match seat.role {
        ResearchRole::Checker => Vec::new(),
        ResearchRole::Researcher => vec![save_passage],
        ResearchRole::Lead => vec![
            set_plan_definition(&set_plan_copy()?, seat.handle.limits.questions),
            save_passage,
            publish_report_definition(&publish_report_copy()?),
        ],
    };
    Ok(tools.into_iter().map(changing_nothing).collect())
}

fn changing_nothing(mut tool: Value) -> Value {
    if let Some(fields) = tool.as_object_mut() {
        fields.insert("annotations".to_owned(), json!({"readOnlyHint":true}));
    }
    tool
}

fn text(copy: &ToolCopy, name: &str, limit: usize) -> Value {
    json!({
        "type":"string",
        "minLength":1,
        "maxLength":limit,
        "description":param_description(copy, name),
    })
}

fn set_plan_definition(copy: &ToolCopy, questions: usize) -> Value {
    json!({
        "name":copy.tool.name,
        "description":copy.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":{
                "questions":{
                    "type":"array",
                    "minItems":1,
                    "maxItems":questions,
                    "description":param_description(copy, "questions"),
                    "items":{
                        "type":"object",
                        "properties":{
                            "text":text(copy, "text", RESEARCH_QUESTION_LIMIT_BYTES),
                            "state":{
                                "type":"string",
                                "enum":["open","answered","unanswered"],
                                "description":param_description(copy, "state"),
                            }
                        },
                        "required":["text","state"],
                        "additionalProperties":false
                    }
                }
            },
            "required":["questions"],
            "additionalProperties":false
        }
    })
}

fn save_passage_definition(copy: &ToolCopy) -> Value {
    json!({
        "name":copy.tool.name,
        "description":copy.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":{
                "url":text(copy, "url", RESEARCH_URL_LIMIT_BYTES),
                "title":text(copy, "title", RESEARCH_TITLE_LIMIT_BYTES),
                "excerpt":text(copy, "excerpt", RESEARCH_EXCERPT_LIMIT_BYTES),
            },
            "required":["url","title","excerpt"],
            "additionalProperties":false
        }
    })
}

fn publish_report_definition(copy: &ToolCopy) -> Value {
    json!({
        "name":copy.tool.name,
        "description":copy.tool.description,
        "inputSchema":{
            "type":"object",
            "properties":{
                "title":text(copy, "title", RESEARCH_TITLE_LIMIT_BYTES),
                "body":text(copy, "body", RESEARCH_REPORT_LIMIT_BYTES),
                "no_web_access":text(copy, "no_web_access", NO_WEB_ACCESS_LIMIT_BYTES),
            },
            "additionalProperties":false
        }
    })
}
