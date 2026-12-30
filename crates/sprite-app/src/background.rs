//! Work that goes on while the window can be used. Browsers only have the one thread
//! here, so there it is done in between, a piece at a time.

#[cfg(not(target_arch = "wasm32"))]
mod system {
    use std::{sync::mpsc::{Sender, channel}, thread::JoinHandle};

    pub struct Work(JoinHandle<()>);

    impl Work {
        pub fn join(self) {
            let _ = self.0.join();
        }
    }

    pub fn start(work: impl FnOnce() + Send + 'static) -> Work {
        Work(std::thread::spawn(work))
    }

    /// Does one thing after the other, as long as `work` returns that it goes on.
    pub struct Worker<T> {
        jobs: Sender<T>,
        thread: JoinHandle<()>,
    }

    impl<T: Send + 'static> Worker<T> {
        pub fn new(mut work: impl FnMut(T) -> bool + Send + 'static) -> Self {
            let (jobs, todo) = channel();
            let thread = std::thread::spawn(move || while todo.recv().is_ok_and(&mut work) {});
            Self { jobs, thread }
        }

        pub fn send(&self, job: T) {
            let _ = self.jobs.send(job);
        }

        /// Waits until everything is done.
        pub fn finish(self) {
            drop(self.jobs);
            let _ = self.thread.join();
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod system {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};

    use wasm_bindgen::{JsCast as _, prelude::Closure};

    /// Long enough for the window to show that something goes on.
    const PAUSE: i32 = 30;

    pub struct Work;

    impl Work {
        /// It can't be waited for, but nothing else goes on while it does.
        pub fn join(self) {}
    }

    fn later(work: impl FnOnce() + 'static, pause: i32) {
        let work = Closure::once_into_js(work);
        let window = web_sys::window().expect("there is a page");
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(work.unchecked_ref(), pause);
    }

    pub fn start(work: impl FnOnce() + Send + 'static) -> Work {
        later(work, PAUSE);
        Work
    }

    type Handler<T> = Box<dyn FnMut(T) -> bool>;

    /// Does one thing after the other, as long as `work` returns that it goes on.
    pub struct Worker<T>(Rc<Inside<T>>);

    struct Inside<T> {
        jobs: RefCell<VecDeque<T>>,
        work: RefCell<Option<Handler<T>>>,
    }

    impl<T: Send + 'static> Worker<T> {
        pub fn new(work: impl FnMut(T) -> bool + Send + 'static) -> Self {
            Self(Rc::new(Inside { jobs: RefCell::default(), work: RefCell::new(Some(Box::new(work))) }))
        }

        pub fn send(&self, job: T) {
            self.0.jobs.borrow_mut().push_back(job);
            if self.0.jobs.borrow().len() == 1 {
                let inside = Rc::clone(&self.0);
                later(move || step(inside), 0);
            }
        }

        pub fn finish(self) {
            let mut jobs = self.0.jobs.take();
            if let Some(mut work) = self.0.work.take() {
                while jobs.pop_front().is_some_and(&mut work) {}
            }
        }
    }

    fn step<T: 'static>(inside: Rc<Inside<T>>) {
        let Some(job) = inside.jobs.borrow_mut().pop_front() else {
            return;
        };
        let goes_on = inside.work.borrow_mut().as_mut().is_some_and(|work| work(job));
        if !goes_on {
            inside.jobs.borrow_mut().clear();
        } else if !inside.jobs.borrow().is_empty() {
            later(move || step(inside), 0);
        }
    }
}

pub use system::*;
