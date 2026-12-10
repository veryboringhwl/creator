#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintIssue {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl std::fmt::Display for LintIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}

pub fn lint_patches(source: &str) -> Vec<LintIssue> {
    let chars: Vec<char> = source.chars().collect();
    let mut issues = Vec::new();
    let mut line = 1usize;
    let mut column = 1usize;
    let mut index = 0usize;

    while index < chars.len() {
        let current = chars[index];

        if current == '\n' {
            line += 1;
            column = 1;
            index += 1;
            continue;
        }

        if current == '/' && chars.get(index + 1) == Some(&'/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }

        if current == '/' && chars.get(index + 1) == Some(&'*') {
            index += 2;
            column += 2;
            while index < chars.len() {
                if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                    index += 2;
                    column += 2;
                    break;
                }
                if chars[index] == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
                index += 1;
            }
            continue;
        }

        if current == '"' || current == '\'' || current == '`' {
            let (next, next_line, next_column) = skip_string(&chars, index, line, column);
            index = next;
            line = next_line;
            column = next_column;
            continue;
        }

        if is_ident_start(current) {
            let start = index;
            let start_line = line;
            let start_column = column;

            while index < chars.len() && is_ident_continue(chars[index]) {
                index += 1;
                column += 1;
            }

            let word: String = chars[start..index].iter().collect();
            if word != "replace" && word != "replaceAll" {
                continue;
            }

            let mut cursor = index;
            while cursor < chars.len() && chars[cursor].is_whitespace() {
                if chars[cursor] == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
                cursor += 1;
            }

            if chars.get(cursor) != Some(&'(') {
                continue;
            }

            let previous = chars[..start]
                .iter()
                .rev()
                .find(|c| !c.is_whitespace())
                .copied();
            if previous.is_some_and(|c| c == '.' || is_ident_continue(c)) {
                continue;
            }

            index = cursor + 1;
            column += 1;

            if let Some((argument, next_index)) = read_argument(&chars, index) {
                advance_position(&chars, index, next_index, &mut line, &mut column);
                index = next_index;

                match argument {
                    MatchArgument::String(value) => {
                        check_match(&value, true, start_line, start_column, &mut issues);
                    }
                    MatchArgument::RegExp(pattern) => {
                        check_match(&pattern, false, start_line, start_column, &mut issues);
                    }
                    MatchArgument::Other => {}
                }

                if let Some((replacement, end)) = read_second_argument(&chars, index) {
                    advance_position(&chars, index, end, &mut line, &mut column);
                    index = end;

                    if contains_try(&replacement) {
                        issues.push(LintIssue {
                            line: start_line,
                            column: start_column,
                            message: format!(
                                "`{word}` replacement contains a `try` statement; a failed replacement must reach the patch engine instead of being swallowed"
                            ),
                        });
                    }
                }
            }

            continue;
        }

        index += 1;
        column += 1;
    }

    issues
}

enum MatchArgument {
    String(String),
    RegExp(String),
    Other,
}

fn check_match(
    value: &str,
    is_string: bool,
    line: usize,
    column: usize,
    issues: &mut Vec<LintIssue>,
) {
    if value.is_empty() {
        issues.push(LintIssue {
            line,
            column,
            message: "patch match is empty; it would rewrite the start of any module".into(),
        });
        return;
    }

    if !is_string {
        let unbounded = value.contains(".*") || value.contains(".+");
        if unbounded {
            issues.push(LintIssue {
                line,
                column,
                message: "patch match uses an unbounded `.*`/`.+` wildcard; anchor it with literal text so it cannot drift onto other code".into(),
            });
        }
    }
}

fn read_argument(chars: &[char], start: usize) -> Option<(MatchArgument, usize)> {
    let mut index = start;

    while index < chars.len() && chars[index].is_whitespace() {
        index += 1;
    }

    match chars.get(index)? {
        '"' | '\'' => {
            let (value, end) = read_string(chars, index)?;
            Some((MatchArgument::String(value), end))
        }
        '`' => {
            let (value, end) = read_string(chars, index)?;
            Some((MatchArgument::String(value), end))
        }
        '/' => {
            let (value, end) = read_regex(chars, index)?;
            Some((MatchArgument::RegExp(value), end))
        }
        _ => {
            let end = skip_argument(chars, index)?;
            Some((MatchArgument::Other, end))
        }
    }
}

fn read_string(chars: &[char], start: usize) -> Option<(String, usize)> {
    let quote = chars[start];
    let mut index = start + 1;
    let mut value = String::new();

    while index < chars.len() {
        let current = chars[index];

        if current == '\\' {
            if let Some(escaped) = chars.get(index + 1) {
                value.push(*escaped);
                index += 2;
                continue;
            }
            break;
        }

        if current == quote {
            return Some((value, index + 1));
        }

        value.push(current);
        index += 1;
    }

    None
}

fn read_regex(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut index = start + 1;
    let mut value = String::new();
    let mut in_class = false;

    while index < chars.len() {
        let current = chars[index];

        if current == '\\' {
            value.push(current);
            if let Some(escaped) = chars.get(index + 1) {
                value.push(*escaped);
                index += 2;
                continue;
            }
            break;
        }

        if current == '[' {
            in_class = true;
        } else if current == ']' {
            in_class = false;
        } else if current == '/' && !in_class {
            return Some((value, index + 1));
        }

        value.push(current);
        index += 1;
    }

    None
}

fn skip_argument(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    let mut depth = 0usize;

    while index < chars.len() {
        match chars[index] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                if depth == 0 {
                    return Some(index);
                }
                depth -= 1;
            }
            ',' if depth == 0 => return Some(index),
            '"' | '\'' | '`' => {
                let (end, _, _) = skip_string(chars, index, 0, 0);
                index = end;
                continue;
            }
            _ => {}
        }

        index += 1;
    }

    Some(index)
}

fn read_second_argument(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut index = start;

    while index < chars.len() && chars[index].is_whitespace() {
        index += 1;
    }

    if chars.get(index) != Some(&',') {
        return None;
    }

    index += 1;
    let end = skip_argument(chars, index)?;
    Some((chars[index..end].iter().collect(), end))
}

fn advance_position(
    chars: &[char],
    start: usize,
    end: usize,
    line: &mut usize,
    column: &mut usize,
) {
    for value in &chars[start..end] {
        if *value == '\n' {
            *line += 1;
            *column = 1;
        } else {
            *column += 1;
        }
    }
}

fn contains_try(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0usize;

    while index < chars.len() {
        if chars[index] == '"' || chars[index] == '\'' || chars[index] == '`' {
            let (end, _, _) = skip_string(&chars, index, 0, 0);
            index = end;
            continue;
        }

        if is_ident_start(chars[index]) {
            let start = index;
            while index < chars.len() && is_ident_continue(chars[index]) {
                index += 1;
            }

            let word: String = chars[start..index].iter().collect();
            if word == "try" {
                let mut next = index;
                while next < chars.len() && chars[next].is_whitespace() {
                    next += 1;
                }
                if chars.get(next) == Some(&'{') {
                    return true;
                }
            }

            continue;
        }

        index += 1;
    }

    false
}

fn skip_string(chars: &[char], start: usize, line: usize, column: usize) -> (usize, usize, usize) {
    let quote = chars[start];
    let mut index = start + 1;
    let mut current_line = line;
    let mut current_column = column + 1;

    while index < chars.len() {
        let current = chars[index];

        if current == '\\' {
            index += 2;
            current_column += 2;
            continue;
        }

        if current == quote {
            return (index + 1, current_line, current_column + 1);
        }

        if current == '\n' {
            current_line += 1;
            current_column = 1;
        } else {
            current_column += 1;
        }

        index += 1;
    }

    (index, current_line, current_column)
}

fn is_ident_start(value: char) -> bool {
    value.is_ascii_alphabetic() || value == '_' || value == '$'
}

fn is_ident_continue(value: char) -> bool {
    value.is_ascii_alphanumeric() || value == '_' || value == '$'
}
