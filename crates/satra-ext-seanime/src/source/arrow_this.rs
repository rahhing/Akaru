use std::mem;

use oxc::{
    allocator::{TakeIn, Vec as ArenaVec},
    ast::{
        ast::{
            ArrowFunctionExpression, ClassBody, Expression, Function, Program, Statement,
            ThisExpression,
        },
        builder::AstBuilder,
    },
    ast_visit::{
        VisitMut,
        walk_mut::{walk_arrow_function_expression, walk_class_body, walk_function},
    },
    span::SPAN,
    syntax::scope::ScopeFlags,
};

#[derive(Debug, Default)]
struct ArrowFrame {
    uses_this: bool,
    nested_arrow_uses_this: bool,
}

impl ArrowFrame {
    fn needs_own_this(&self) -> bool {
        self.nested_arrow_uses_this && !self.uses_this
    }

    fn reaches_this(&self) -> bool {
        self.uses_this || self.nested_arrow_uses_this
    }
}

struct ArrowThisAnchor<'a> {
    builder: AstBuilder<'a>,
    frames: Vec<ArrowFrame>,
    anchored: usize,
}

impl<'a> ArrowThisAnchor<'a> {
    fn this_expression(&self) -> Expression<'a> {
        Expression::new_this_expression(SPAN, &self.builder)
    }

    fn anchor(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        let this = self.this_expression();

        if let Some(body) = arrow.get_function_body_mut() {
            body.statements.insert(
                0,
                Statement::new_expression_statement(SPAN, this, &self.builder),
            );
        } else if let Some(expression) = arrow.get_expression_mut() {
            let original = expression.take_in(&self.builder);

            *expression = Expression::new_sequence_expression(
                SPAN,
                ArenaVec::from_array_in([this, original], &self.builder),
                &self.builder,
            );
        }
        self.anchored += 1;
    }

    fn in_fresh_this_scope(&mut self, visit: impl FnOnce(&mut Self)) {
        let outer = mem::take(&mut self.frames);

        visit(self);
        self.frames = outer;
    }
}

impl<'a> VisitMut<'a> for ArrowThisAnchor<'a> {
    fn visit_this_expression(&mut self, _: &mut ThisExpression) {
        if let Some(frame) = self.frames.last_mut() {
            frame.uses_this = true;
        }
    }

    fn visit_function(&mut self, function: &mut Function<'a>, flags: ScopeFlags) {
        self.in_fresh_this_scope(|anchor| walk_function(anchor, function, flags));
    }

    fn visit_class_body(&mut self, body: &mut ClassBody<'a>) {
        self.in_fresh_this_scope(|anchor| walk_class_body(anchor, body));
    }

    fn visit_arrow_function_expression(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        self.frames.push(ArrowFrame::default());
        walk_arrow_function_expression(self, arrow);

        let frame = self.frames.pop().unwrap_or_default();

        if frame.needs_own_this() {
            self.anchor(arrow);
        }
        if frame.reaches_this()
            && let Some(parent) = self.frames.last_mut()
        {
            parent.nested_arrow_uses_this = true;
        }
    }
}

pub(super) fn anchor_this_in_nested_arrows<'a>(
    builder: AstBuilder<'a>,
    program: &mut Program<'a>,
) -> usize {
    let mut anchor = ArrowThisAnchor {
        builder,
        frames: Vec::new(),
        anchored: 0,
    };

    anchor.visit_program(program);
    anchor.anchored
}
