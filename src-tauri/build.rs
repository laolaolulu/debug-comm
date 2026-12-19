use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    path::PathBuf,
};
use swc_common::{SourceMap, Spanned};
use swc_ecma_ast::*;
use swc_ecma_parser::{EsSyntax, Parser, StringInput, Syntax};
use swc_ecma_visit::{Visit, VisitWith};

/// 仅提取可静态确定的 JSON 字面量，不执行表单代码。
fn literal(expr: &Expr) -> Option<Value> {
    match expr {
        Expr::Lit(Lit::Str(s)) => Some(json!(s.value.to_string_lossy())),
        Expr::Lit(Lit::Bool(b)) => Some(json!(b.value)),
        Expr::Lit(Lit::Null(_)) => Some(Value::Null),
        Expr::Lit(Lit::Num(n)) => serde_json::from_str(&n.value.to_string()).ok(),
        Expr::Array(a) => a
            .elems
            .iter()
            .map(|item| {
                let item = item.as_ref()?;
                if item.spread.is_some() {
                    return None;
                }
                literal(&item.expr)
            })
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        Expr::Object(o) => {
            let mut result = serde_json::Map::new();
            for prop in &o.props {
                let PropOrSpread::Prop(prop) = prop else {
                    return None;
                };
                let Prop::KeyValue(kv) = &**prop else {
                    return None;
                };
                let key = match &kv.key {
                    PropName::Ident(i) => i.sym.to_string(),
                    PropName::Str(s) => s.value.to_string_lossy().into_owned(),
                    _ => return None,
                };
                result.insert(key, literal(&kv.value)?);
            }
            Some(Value::Object(result))
        }
        _ => None,
    }
}

struct Fields<'a> {
    source: &'a SourceMap,
    names: HashSet<String>,
    defaults: BTreeMap<String, Value>,
    required: Vec<String>,
}

impl Visit for Fields<'_> {
    /// 列表整体写入节点，行内字段只属于当前行。
    fn visit_jsx_element(&mut self, el: &JSXElement) {
        let opening = &el.opening;
        if let JSXElementName::Ident(tag) = &opening.name {
            // 联动容器的 name 是依赖列表，只采集其内部表单字段。
            if tag.sym.starts_with("ProForm")
                && !matches!(tag.sym.as_ref(), "ProForm" | "ProFormDependency")
            {
                let location = self.source.span_to_string(opening.span());
                let mut name = None;
                let mut initial = None;
                let mut required = false;
                for attr in &opening.attrs {
                    let JSXAttrOrSpread::JSXAttr(a) = attr else {
                        continue;
                    };
                    let JSXAttrName::Ident(key) = &a.name else {
                        continue;
                    };
                    let key = key.sym.as_ref();
                    if !matches!(key, "name" | "initialValue" | "rules" | "required") {
                        continue;
                    }
                    let value = match &a.value {
                        Some(JSXAttrValue::Str(s)) => Some(json!(s.value.to_string_lossy())),
                        Some(JSXAttrValue::JSXExprContainer(JSXExprContainer {
                            expr: JSXExpr::Expr(e),
                            ..
                        })) => literal(e),
                        None => Some(json!(true)),
                        _ => None,
                    }
                    .unwrap_or_else(|| panic!("{location}: {key} must be static"));
                    match key {
                        "name" => {
                            name = Some(
                                value
                                    .as_str()
                                    .expect("expected string field name")
                                    .to_owned(),
                            )
                        }
                        "initialValue" => initial = Some(value),
                        "required" => required |= value == true,
                        "rules" => {
                            required |= value
                                .as_array()
                                .expect("expected rules array")
                                .iter()
                                .any(|rule| rule["required"] == true)
                        }
                        _ => (),
                    }
                }
                if let Some(name) = name {
                    assert!(
                        !matches!(name.as_str(), "name" | "description")
                            && self.names.insert(name.clone()),
                        "{location}: duplicate or reserved field {name}"
                    );
                    if let Some(value) = initial {
                        self.defaults.insert(name.clone(), value);
                    }
                    if required {
                        self.required.push(name);
                    }
                }
                if tag.sym == "ProFormList" {
                    return;
                }
            }
        }
        el.visit_children_with(self);
    }
}

/// 将内置 JSX 的参数表写入 Cargo 构建目录。
fn main() {
    let dir = "../src/stepForms";
    println!("cargo:rerun-if-changed={dir}");
    let source = SourceMap::default();
    let mut forms = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("jsx") {
            continue;
        }
        let file = source.load_file(&path).unwrap();
        let mut parser = Parser::new(
            Syntax::Es(EsSyntax {
                jsx: true,
                ..Default::default()
            }),
            StringInput::from(&*file),
            None,
        );
        let module = parser
            .parse_module()
            .unwrap_or_else(|e| panic!("{}: {:?}", source.span_to_string(e.span()), e.kind()));
        let errors = parser.take_errors();
        assert!(errors.is_empty(), "{path:?}: {errors:?}");
        let mut fields = Fields {
            source: &source,
            names: HashSet::new(),
            defaults: BTreeMap::new(),
            required: Vec::new(),
        };
        module.visit_with(&mut fields);
        forms.insert(
            path.file_stem().unwrap().to_owned().into_string().unwrap(),
            json!({"defaults": fields.defaults, "required":fields.required}),
        );
    }
    // 两种角色共用寄存器表单，分别叠加节点 JSX 中的专属参数。
    let shared = forms.remove("ModbusForm").expect("missing ModbusForm.jsx");
    for role in ["ModbusPollStep", "ModbusSlaveStep"] {
        let form = forms.get_mut(role).expect("missing Modbus role form");
        form["defaults"].as_object_mut().unwrap()
            .extend(shared["defaults"].as_object().unwrap().clone());
        form["required"].as_array_mut().unwrap()
            .extend(shared["required"].as_array().unwrap().iter().cloned());
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("forms.json");
    fs::write(output, serde_json::to_vec(&forms).unwrap()).unwrap();
    tauri_build::build()
}
