use super::*;

pub(crate) fn menu_selection_ids(target:&str)->Vec<String> {
    let Some(context)=try_consume_context::<TimelineSelection>() else {return Vec::new();};
    let ids=context.ids.read();
    if !ids.iter().any(|id|id==target) {return Vec::new();}
    context.session.read().as_ref().map(|active|active.project.expand_linked_ids(&ids)).unwrap_or_default()
}

fn delete_ids(mut context:TimelineSelection,ids:Vec<String>,owner:Option<(String,Option<String>)>)->bool {
    if ids.len()<2 || (context.busy)() || editor_commands::editor_edits_pending() {return false;}
    if !context.session.peek().as_ref().is_some_and(|active|
        owner.as_ref().is_some_and(|owner|active.output_path==owner.0&&active.native_session_id()==owner.1)) {
        context.error.set("The project changed. Select the clips again.".into());return false;
    }
    submit_editor_edit(EditOperation::DeleteSelection {ids},context.session,context.busy,
        context.error,context.can_undo,context.can_redo);
    true
}

pub(crate) fn delete_selected()->bool {
    let Some(context)=try_consume_context::<TimelineSelection>() else {return false;};
    let ids=context.ids.peek().clone();
    let owner=context.session.peek().as_ref().map(|active|(active.output_path.clone(),active.native_session_id()));
    delete_ids(context,ids,owner)
}

#[component]
pub(crate) fn SelectionActions(target:String,on_close:EventHandler<()>)->Element {
    let Some(context)=try_consume_context::<TimelineSelection>() else {return rsx! {};};
    let ids=menu_selection_ids(&target);
    let owner=context.session.read().as_ref().map(|active|(active.output_path.clone(),active.native_session_id()));
    let disabled=(context.busy)()||editor_commands::editor_edits_pending();
    rsx! {if ids.len()>1 {
        div {class:"timeline-selection-actions",onclick:move |_|on_close.call(()),
            LinkControls {menu:true}
            button {r#type:"button",class:"dropdown-option",role:"menuitem",aria_label:"Delete selected clips",disabled,
                onclick:move |_|{delete_ids(context,ids.clone(),owner.clone());},
                Trash {size:15} "Delete"
            }
        }
    }}
}
