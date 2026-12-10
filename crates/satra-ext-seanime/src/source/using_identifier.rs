use oxc::{
    allocator::Allocator,
    ast::ast::{
        AssignmentTargetPropertyIdentifier, BindingIdentifier, BindingProperty,
        IdentifierReference, ObjectProperty, Program,
    },
    ast_visit::{
        Visit, VisitMut,
        walk::walk_assignment_target_property_identifier,
        walk_mut::{walk_binding_property, walk_object_property},
    },
    str::Ident,
};

const CONTEXTUAL_KEYWORD: &str = "using";

#[derive(Debug, Default)]
struct UsingCensus {
    identifiers: usize,
    in_shorthand_assignment: bool,
}

impl<'a> Visit<'a> for UsingCensus {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == CONTEXTUAL_KEYWORD {
            self.identifiers += 1;
        }
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if it.name == CONTEXTUAL_KEYWORD {
            self.identifiers += 1;
        }
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        it: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        if it.binding.name == CONTEXTUAL_KEYWORD {
            self.in_shorthand_assignment = true;
        }
        walk_assignment_target_property_identifier(self, it);
    }
}

struct UsingRename<'a> {
    replacement: Ident<'a>,
}

impl<'a> VisitMut<'a> for UsingRename<'a> {
    fn visit_identifier_reference(&mut self, it: &mut IdentifierReference<'a>) {
        if it.name == CONTEXTUAL_KEYWORD {
            it.name = self.replacement;
        }
    }

    fn visit_binding_identifier(&mut self, it: &mut BindingIdentifier<'a>) {
        if it.name == CONTEXTUAL_KEYWORD {
            it.name = self.replacement;
        }
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        if it.shorthand && it.key.is_specific_static_name(CONTEXTUAL_KEYWORD) {
            it.shorthand = false;
        }
        walk_object_property(self, it);
    }

    fn visit_binding_property(&mut self, it: &mut BindingProperty<'a>) {
        if it.shorthand && it.key.is_specific_static_name(CONTEXTUAL_KEYWORD) {
            it.shorthand = false;
        }
        walk_binding_property(self, it);
    }
}

fn unused_name(source: &str) -> String {
    let mut name = format!("{CONTEXTUAL_KEYWORD}$");

    while source.contains(&name) {
        name.push('$');
    }
    name
}

pub(super) fn rename_using_identifiers<'a>(
    allocator: &'a Allocator,
    source: &str,
    program: &mut Program<'a>,
) -> usize {
    let mut census = UsingCensus::default();

    census.visit_program(program);
    if census.identifiers == 0 || census.in_shorthand_assignment {
        return 0;
    }

    let replacement = Ident::from(allocator.alloc_str(&unused_name(source)));

    UsingRename { replacement }.visit_program(program);
    census.identifiers
}
