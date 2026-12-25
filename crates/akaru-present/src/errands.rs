use std::{
    io,
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};

type Errand = Box<dyn FnOnce() + Send>;

pub(crate) struct Errands(Sender<Errand>);

impl Errands {
    pub(crate) fn begin() -> io::Result<Self> {
        let (errands, given) = mpsc::channel::<Errand>();

        thread::Builder::new()
            .name("akaru-errands".into())
            .spawn(move || {
                for errand in given {
                    errand();
                }
            })?;

        Ok(Self(errands))
    }

    pub(crate) fn run(&self, errand: impl FnOnce() + Send + 'static) {
        let _ended = self.0.send(Box::new(errand));
    }

    pub(crate) fn finish_within(
        &self,
        limit: Duration,
        errand: impl FnOnce() + Send + 'static,
    ) -> bool {
        let (done, finished) = mpsc::channel();

        self.run(move || {
            errand();

            let _gone = done.send(());
        });

        finished.recv_timeout(limit).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    use super::Errands;

    #[test]
    fn errands_keep_their_order() {
        let errands = Errands::begin().unwrap();
        let (told, heard) = mpsc::channel();

        for number in 0..5 {
            let told = told.clone();

            errands.run(move || told.send(number).unwrap());
        }

        assert!(errands.finish_within(Duration::from_secs(5), || {}));
        assert_eq!(heard.try_iter().collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn an_errand_that_never_ends_holds_nobody_up() {
        let errands = Errands::begin().unwrap();
        let (_open, closed) = mpsc::channel::<()>();
        let begun = Instant::now();

        errands.run(move || {
            let _never = closed.recv();
        });

        assert!(!errands.finish_within(Duration::from_millis(50), || {}));
        assert!(begun.elapsed() < Duration::from_secs(5));
    }
}
