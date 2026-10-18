use super::*;

pub(super) const BUBBLE_EXIT_MS:i32=140;

/// Retain the real menu during exit without delaying its business action.
/// Reopening cancels stale cleanup; unmounting cancels the scoped task.
pub(super) fn use_bubble_presence<T:Clone+PartialEq+'static>(source:Signal<Option<T>>)->(Option<T>,bool) {
    let mut retained=use_signal(||source());
    let mut revision=use_signal(||0_u64);
    use_effect(move || {
        let next=source();
        let ticket=revision.peek().wrapping_add(1);
        revision.set(ticket);
        if let Some(next)=next {
            retained.set(Some(next));
        } else if retained.peek().is_some() {
            spawn(async move {
                if !prefers_reduced_motion() {sleep_ms(BUBBLE_EXIT_MS).await;}
                if exit_is_current(ticket,*revision.peek(),source.peek().is_some()) {retained.set(None);}
            });
        }
    });
    let current=source();
    let closing=current.is_none() && retained.read().is_some();
    (current.or_else(||retained()),closing)
}

fn exit_is_current(ticket:u64,revision:u64,reopened:bool)->bool {ticket==revision && !reopened}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_exits_cannot_remove_reopened_or_reclosed_menus() {
        assert!(exit_is_current(1,1,false));
        assert!(!exit_is_current(1,1,true));
        assert!(!exit_is_current(1,2,false));
        assert!(!exit_is_current(1,3,false));
    }
}
