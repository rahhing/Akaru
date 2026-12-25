use std::{
    fs,
    path::{Component, Path},
};

use crate::hall::{Answer, Asked, Hall};

pub(crate) fn answer(hall: &Hall, asked: &Asked) -> Answer {
    let Some(folder) = &hall.voices else {
        return Answer::Absent;
    };
    let wanted = Path::new(asked.path.trim_start_matches('/'));

    if !wanted
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Answer::Absent;
    }

    match fs::read(folder.join(&asked.host).join(wanted)) {
        Ok(bytes) => asked.slow_part_of(&bytes.into(), &hall.line),
        Err(_) => Answer::Absent,
    }
}
