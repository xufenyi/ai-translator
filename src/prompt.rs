use thiserror::Error;

pub const DEFAULT_TEMPLATE: &str = "你是翻译助手。第一对 <translate></translate> 仅用于说明标签格式。请将第二对标签包裹的原文翻译成{{target_language}}。
保持原文的格式和结构。
不要给出任何解释或额外信息，只返回翻译结果。
如果原文已符合目标语言及其文字变体，则直接返回原文。
{{addition}}

<translate>
{{input}}
</translate>";

const OPEN: &str = "<translate>";
const CLOSE: &str = "</translate>";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PromptError {
    #[error("翻译标签必须依次形成两对，且不能嵌套")]
    Tags,
    #[error("提示词中有未闭合的变量")]
    UnclosedVariable,
    #[error("提示词中有未知变量")]
    UnknownVariable,
    #[error("提示词变量 {0} 必须且只能出现一次")]
    VariableCount(&'static str),
    #[error("{{{{input}}}} 必须位于第二对翻译标签内")]
    InputPosition,
}

enum Part<'a> {
    Literal(&'a str),
    TargetLanguage,
    Addition,
    Input,
}

pub struct PromptTemplate<'a> {
    parts: Vec<Part<'a>>,
}

impl<'a> PromptTemplate<'a> {
    pub fn parse(template: &'a str) -> Result<Self, PromptError> {
        let mut tags: Vec<_> = template
            .match_indices(OPEN)
            .chain(template.match_indices(CLOSE))
            .collect();
        tags.sort_unstable_by_key(|&(position, _)| position);
        let [
            (.., OPEN),
            (.., CLOSE),
            (input_start, OPEN),
            (input_end, CLOSE),
        ] = tags.as_slice()
        else {
            return Err(PromptError::Tags);
        };
        let input_region = input_start + OPEN.len()..*input_end;

        let mut cursor = 0;
        let mut parts = Vec::new();
        let mut counts = [0; 3];
        while let Some(relative) = template[cursor..].find("{{") {
            let start = cursor + relative;
            let key_start = start + 2;
            let end = key_start
                + template[key_start..]
                    .find("}}")
                    .ok_or(PromptError::UnclosedVariable)?;
            let (index, part) = match &template[key_start..end] {
                "target_language" => (0, Part::TargetLanguage),
                "addition" => (1, Part::Addition),
                "input" => {
                    if !input_region.contains(&start) || end + 2 > input_region.end {
                        return Err(PromptError::InputPosition);
                    }
                    (2, Part::Input)
                }
                _ => return Err(PromptError::UnknownVariable),
            };
            parts.push(Part::Literal(&template[cursor..start]));
            parts.push(part);
            counts[index] += 1;
            cursor = end + 2;
        }
        for (count, name) in counts
            .into_iter()
            .zip(["target_language", "addition", "input"])
        {
            if count != 1 {
                return Err(PromptError::VariableCount(name));
            }
        }
        parts.push(Part::Literal(&template[cursor..]));
        Ok(Self { parts })
    }

    pub fn render(&self, target_language: &str, addition: &str, input: &str) -> String {
        let mut prompt = String::new();
        for part in &self.parts {
            prompt.push_str(match part {
                Part::Literal(text) => text,
                Part::TargetLanguage => target_language,
                Part::Addition => addition,
                Part::Input => input,
            });
        }
        prompt
    }
}
