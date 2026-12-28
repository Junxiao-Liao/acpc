const LONGEST_NAME: usize = 64;

pub(crate) fn normalize_name(input: &str) -> Option<String> {
    let name = input.trim().to_ascii_lowercase();
    let is_plain = |character: char| {
        character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-' | '@')
    };
    let fits = !name.is_empty() && name.len() <= LONGEST_NAME && name.chars().all(is_plain);
    let is_a_path = name.chars().all(|character| character == '.');
    (fits && !is_a_path).then_some(name)
}
