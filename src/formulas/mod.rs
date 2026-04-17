mod compiled;
mod error;
mod evaluator;
mod parser;
mod resolver;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

pub use compiled::{compile_expression, CompiledExpr, CompiledExpression};
pub use error::FormulaError;
pub use evaluator::evaluate_compiled;
pub use parser::{parse_expression, BinaryOp, Expr, UnaryOp, Value};
pub use resolver::{json_to_value, value_to_json, FormulaResolver, JsonResolver};

pub fn compile_formula(input: &str) -> Result<CompiledExpression, FormulaError> {
    let parsed = parse_expression(input)?;
    compile_expression(parsed)
}

#[derive(Default)]
pub struct FormulaCache {
    cache: RwLock<HashMap<String, Arc<CompiledExpression>>>,
}

impl FormulaCache {
    pub fn get_or_compile(&self, formula: &str) -> Result<Arc<CompiledExpression>, FormulaError> {
        if let Some(hit) = self
            .cache
            .read()
            .expect("formula cache poisoned")
            .get(formula)
            .cloned()
        {
            return Ok(hit);
        }

        let compiled = Arc::new(compile_formula(formula)?);
        self.cache
            .write()
            .expect("formula cache poisoned")
            .insert(formula.to_string(), compiled.clone());
        Ok(compiled)
    }
}

#[cfg(test)]
mod tests;
