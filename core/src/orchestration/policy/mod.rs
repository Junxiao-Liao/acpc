pub(crate) mod candidates;
pub(crate) mod permission;
pub(crate) mod redaction;
pub(crate) mod roles;
pub(crate) mod shell_syntax;

pub(crate) use candidates::{CandidateProblem, candidate_problem};
pub(crate) use roles::{
    DelegationChannel, first_prompt, interrupted_report, orphaned_summary, resume_continuation,
    resume_default_guidance, resume_instruction, resume_wrapped_task, role_prompt,
};
