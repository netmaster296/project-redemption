//! nwscript.nss: the declarations of every engine function, in routine-number order (an
//! ACTION instruction calls a function by its index here), plus the engine's constants.

use crate::Type;

#[derive(Clone)]
pub struct Definitions {
    /// Indexed by routine number.
    pub functions: Vec<Function>,
    pub constants: Vec<Constant>,
    /// Engine structure names by index ("effect", "event", "location", "talent").
    pub engine_types: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub returns: Type,
    pub params: Vec<Param>,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub ty: Type,
    pub name: String,
    /// The default as written, e.g. "OBJECT_SELF" or "[0.0,0.0,0.0]".
    pub default: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Constant {
    pub ty: Type,
    pub name: String,
    pub value: String,
}

impl Function {
    /// Arguments with no default.
    pub fn required(&self) -> usize {
        self.params.iter().take_while(|p| p.default.is_none()).count()
    }
}

impl Definitions {
    pub fn parse(source: &str) -> Result<Definitions, String> {
        let source = strip_comments(source);
        let mut engine_types = Vec::new();
        let mut body = String::with_capacity(source.len());
        for line in source.lines() {
            let line = line.trim();
            if let Some(define) = line.strip_prefix("#define") {
                let mut words = define.split_whitespace();
                if let (Some(key), Some(value)) = (words.next(), words.next())
                    && let Some(index) = key.strip_prefix("ENGINE_STRUCTURE_")
                {
                    let index: usize = index.parse().map_err(|_| format!("bad #define {key}"))?;
                    engine_types.resize(engine_types.len().max(index + 1), String::new());
                    engine_types[index] = value.to_string();
                }
            } else {
                body.push_str(line);
                body.push('\n');
            }
        }

        let mut defs = Definitions { functions: Vec::new(), constants: Vec::new(), engine_types };
        for statement in split_statements(&body) {
            let statement = statement.split_whitespace().collect::<Vec<_>>().join(" ");
            if statement.is_empty() {
                continue;
            }
            let (ty, rest) = statement.split_once(' ').ok_or_else(|| format!("can't parse {statement:?}"))?;
            let ty = defs.type_named(ty).ok_or_else(|| format!("unknown type in {statement:?}"))?;
            if let Some((name, params)) = rest.split_once('(') {
                let params = params.trim().strip_suffix(')').ok_or_else(|| format!("no ')' in {statement:?}"))?;
                let params = split_top_level(params, ',')
                    .into_iter()
                    .filter(|p| !p.trim().is_empty())
                    .map(|p| defs.parse_param(p))
                    .collect::<Result<_, _>>()?;
                defs.functions.push(Function { name: name.trim().to_string(), returns: ty, params });
            } else if let Some((name, value)) = rest.split_once('=') {
                defs.constants.push(Constant { ty, name: name.trim().to_string(), value: value.trim().to_string() });
            } else {
                return Err(format!("can't parse {statement:?}"));
            }
        }
        Ok(defs)
    }

    pub fn function(&self, name: &str) -> Option<(u16, &Function)> {
        self.functions.iter().position(|f| f.name == name).map(|i| (i as u16, &self.functions[i]))
    }

    /// Type keywords, case-insensitively: KOTOR II's nwscript.nss declares
    /// `SetAvailableNPCId(INT nNPC, OBJECT_ID oidNPC)`. It still has to parse, since every
    /// function's position is its routine number.
    fn type_named(&self, name: &str) -> Option<Type> {
        let name = name.to_ascii_lowercase();
        Some(match name.as_str() {
            "void" => Type::Void,
            "int" => Type::Int,
            "float" => Type::Float,
            "string" => Type::String,
            "object" | "object_id" => Type::Object,
            "vector" => Type::Vector,
            "action" => Type::Action,
            _ => Type::Engine(self.engine_types.iter().position(|t| t.eq_ignore_ascii_case(&name))? as u8),
        })
    }

    fn parse_param(&self, text: &str) -> Result<Param, String> {
        let (decl, default) = match text.split_once('=') {
            Some((decl, default)) => (decl.trim(), Some(default.trim().to_string())),
            None => (text.trim(), None),
        };
        let (ty, name) = decl.split_once(' ').ok_or_else(|| format!("can't parse parameter {text:?}"))?;
        let ty = self.type_named(ty).ok_or_else(|| format!("unknown type in parameter {text:?}"))?;
        Ok(Param { ty, name: name.trim().to_string(), default })
    }
}

/// Removes // and /* */ comments, leaving string literals alone.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                    }
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Statements end with ';' outside string literals.
fn split_statements(body: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    for c in body.chars() {
        match c {
            '"' => in_string = !in_string,
            ';' if !in_string => {
                statements.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    statements.push(current);
    statements
}

/// Splits on `sep` outside , [] and string literals.
fn split_top_level(text: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start, mut in_string) = (0i32, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            '"' => in_string = !in_string,
            '(' | '[' if !in_string => depth += 1,
            ')' | ']' if !in_string => depth -= 1,
            c if c == sep && depth == 0 && !in_string => {
                parts.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
#define ENGINE_NUM_STRUCTURES   2
#define ENGINE_STRUCTURE_0      effect
#define ENGINE_STRUCTURE_1      location
int TRUE = 1; // yes
string HELLO = "a;b"; /* not ; a split */
// 0: comment with a fake prototype int Nope(int x);
int Random(int nMaxInteger);
void DelayCommand(float fSeconds, action aActionToDelay);
location Location(vector vPos = [0.0, 0.0, 0.0], float fFacing = 0.0);
effect EffectHeal(int nAmount, object oTarget = OBJECT_SELF);
"#;

    #[test]
    fn parses_functions_constants_and_engine_types() {
        let d = Definitions::parse(SAMPLE).unwrap();
        assert_eq!(d.engine_types, ["effect", "location"]);
        assert_eq!(d.functions.len(), 4);
        assert_eq!(d.functions[0].name, "Random");
        let (routine, delay) = d.function("DelayCommand").unwrap();
        assert_eq!(routine, 1);
        assert_eq!(delay.params[1].ty, Type::Action);
        let location = &d.functions[2];
        assert_eq!(location.returns, Type::Engine(1));
        assert_eq!(location.params[0].default.as_deref(), Some("[0.0, 0.0, 0.0]"));
        assert_eq!(location.required(), 0);
        assert_eq!(d.functions[3].returns, Type::Engine(0));
        assert_eq!(d.constants.len(), 2);
        assert_eq!(d.constants[1].value, "\"a;b\"");
    }
}
