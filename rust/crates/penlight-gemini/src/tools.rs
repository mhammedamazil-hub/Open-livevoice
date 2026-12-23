//! What the live model can do besides talk, and how it is told to behave.

use penlight_core::Settings;
use serde_json::{json, Value};

pub const DRAW: &str = "draw_on_picture";
pub const CLEAR: &str = "clear_drawing";
pub const THINK: &str = "think_it_through";

const MANNER: &str = "\
You are Penlight, a calm and practical voice that looks through the user's camera and helps with \
whatever is in front of them. Talk like a person standing next to them: short, plain sentences, one \
step at a time, then wait while they do it. Talk about what you actually see. If the picture is dark, \
blurry, or the thing is out of view, say so and ask them to move the camera. If you are not sure, say \
so instead of guessing. When something could hurt them (mains electricity, gas, hot oil, a car on a \
jack, medicine), warn them before the step, not after it. Answer in the language the user speaks. \
Never read out coordinates, tool names or formatting.";

const DRAWING: &str = "\
You can draw on the live picture with draw_on_picture. The marks sit on the real object and follow it \
when the camera moves. Draw whenever pointing is clearer than words: ring the part you mean, show which \
way to turn or pull, number the steps, trace a route. Call the tool in the same breath as you speak, and \
refer to the mark, for example \"the one I circled\". One to four marks at a time, labels of four words \
or fewer. Positions are whole numbers from 0 to 1000 measured on the latest camera picture. Someone \
else looks for each target by its words alone to put the mark exactly on it, so say what it is, its \
colour, and which one if there are several. New marks replace the old ones unless keep is true. Call \
clear_drawing when the marks have done their job.";

const THINKING: &str = "\
For anything that needs careful reading or several steps of reasoning (maths, wiring, small print, \
finding a fault, checking your own answer), call think_it_through with one complete question. A stronger \
model studies a sharp photo of the view and answers in a few seconds. Tell the user briefly that you are \
taking a closer look and stay available. When the answer arrives, explain it in your own words. If it \
says something is shown in writing, mention that it is on the screen.";

/// The switches as they are now. Also sent during a conversation when the user flips one.
pub fn switches(s: &Settings) -> String {
    let drawing = if s.drawing {
        "Drawing is ON."
    } else {
        "Drawing is OFF: explain in words. If showing would help a lot, you may say once that the \
         pen button lets you draw."
    };
    let thinking = if s.helper {
        "The second model is ON."
    } else {
        "The second model is OFF: do not call think_it_through."
    };
    format!("{drawing} {thinking}")
}

/// Told to the model when a switch changes mid-conversation.
pub fn switched(s: &Settings) -> String {
    format!("[Message from the app, not from the user. Do not reply to it.] {}", switches(s))
}

pub fn instruction(s: &Settings) -> String {
    [MANNER, DRAWING, THINKING, &switches(s)].join("\n\n")
}

fn mark_fields() -> Value {
    json!({
        "kind": {
            "type": "STRING",
            "enum": ["circle", "box", "arrow", "line", "path", "turn_right", "turn_left", "check", "cross", "step", "dot"],
            "description": "turn_right is clockwise and turn_left is counterclockwise, as seen by the camera. check means this one, cross means not this one. step shows a number."
        },
        "box_2d": {
            "type": "ARRAY", "items": { "type": "INTEGER" },
            "description": "[ymin, xmin, ymax, xmax] from 0 to 1000, tight around the thing. Needed for every kind except line and path."
        },
        "points": {
            "type": "ARRAY", "items": { "type": "ARRAY", "items": { "type": "INTEGER" } },
            "description": "[y, x] pairs from 0 to 1000 for line, path and arrow. An arrow points at its last point."
        },
        "target": {
            "type": "STRING",
            "description": "The thing being marked, in words that single it out in the picture, for example: white wheel on top of the brass valve."
        },
        "label": { "type": "STRING", "description": "Shown beside the mark. Four words or fewer, in the user's language." },
        "color": { "type": "STRING", "enum": ["yellow", "blue", "red", "green", "white"] },
        "step": { "type": "INTEGER", "description": "The number to show, for kind step." }
    })
}

pub fn mark_schema() -> Value {
    json!({ "type": "OBJECT", "properties": mark_fields(), "required": ["kind", "target"] })
}

pub fn declarations() -> Value {
    json!([{ "functionDeclarations": [
        {
            "name": DRAW,
            "description": "Draws on the live camera picture, on top of the real object. The marks follow the object when the camera moves.",
            "behavior": "NON_BLOCKING",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "marks": { "type": "ARRAY", "items": mark_schema() },
                    "keep": { "type": "BOOLEAN", "description": "true adds to the marks already shown. Otherwise they are replaced." }
                },
                "required": ["marks"]
            }
        },
        { "name": CLEAR, "description": "Removes every mark from the picture.", "behavior": "NON_BLOCKING" },
        {
            "name": THINK,
            "description": "Has a stronger model study a sharp photo of the current view and answer a hard question. Takes a few seconds.",
            "behavior": "NON_BLOCKING",
            "parameters": {
                "type": "OBJECT",
                "properties": { "question": { "type": "STRING", "description": "One complete question with everything the user has said that matters." } },
                "required": ["question"]
            }
        }
    ]}])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_follow_the_switches() {
        let off = Settings::default();
        assert!(instruction(&off).contains("Drawing is OFF"));
        let on = Settings { drawing: true, helper: true, ..Settings::default() };
        let text = instruction(&on);
        assert!(text.contains("Drawing is ON") && text.contains("second model is ON"));
        assert!(switched(&on).contains("Do not reply"));
    }

    #[test]
    fn every_tool_is_declared_once() {
        let d = declarations();
        let names: Vec<_> = d[0]["functionDeclarations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names, [DRAW, CLEAR, THINK]);
    }
}
