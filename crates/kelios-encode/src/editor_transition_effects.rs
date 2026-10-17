//! Transition expressions use RGB planes and normalized top-left coordinates.
//! FFmpeg's P runs from 1 (outgoing) to 0 (incoming). Keep the formulas in
//! assets/transition-effects.js synchronized and exercise every kind in exports.
use kelios_project::TransitionKind;

fn sample(source:&str,x:&str,y:&str)->String {
    format!("if(eq(PLANE,0),{source}0({x},{y}),if(eq(PLANE,1),{source}1({x},{y}),{source}2({x},{y})))")
}
fn blend(a:String,b:String)->String {format!("({a})*P+({b})*(1-P)")}

pub(super) fn expression(kind:TransitionKind)->String {
    use TransitionKind::*;
    let effect=match kind {
        Fade=>"A*P+B*(1-P)".into(),
        DipToBlack=>"if(gte(P,0.5),A*(2*P-1),B*(1-2*P))".into(),
        WhiteFlash=>"if(gte(P,0.5),A*(2*P-1),B*(1-2*P))+255*(1-abs(2*P-1))".into(),
        SlideLeft=>format!("if(lt(X,W*P),{},{})",sample("a","X+W*(1-P)","Y"),sample("b","X-W*P","Y")),
        MoveRight=>format!("if(lt(X,W*(1-P)),{},{})",sample("b","X+W*P","Y"),sample("a","X-W*(1-P)","Y")),
        MoveUp=>format!("if(lt(Y,H*P),{},{})",sample("a","X","Y+H*(1-P)"),sample("b","X","Y-H*P")),
        MoveDown=>format!("if(lt(Y,H*(1-P)),{},{})",sample("b","X","Y+H*P"),sample("a","X","Y-H*(1-P)")),
        SwipeLeft=>"if(gte(X,W*P),B,A)".into(),
        SwipeRight=>"if(lt(X,W*(1-P)),B,A)".into(),
        SwipeUp=>"if(gte(Y,H*P),B,A)".into(),
        SwipeDown=>"if(lt(Y,H*(1-P)),B,A)".into(),
        Erase=>"if(lte(abs(X/W-0.5),(1-P)*0.5),B,A)".into(),
        Blur|Gauss=>{
            let blur=|source:&str| {
                let mut terms=Vec::new();
                    let weights=if kind==Gauss {[1,4,6,4,1]}else{[1,1,1,1,1]};
                    for (y,wy) in weights.iter().enumerate(){for (x,wx) in weights.iter().enumerate(){
                        terms.push(format!("{}*({})",wx*wy,sample(source,&format!("X+min(W,H)*0.008*(16*P*P*(1-P)*(1-P))*({x}-2)"),&format!("Y+min(W,H)*0.008*(16*P*P*(1-P)*(1-P))*({y}-2)"))));
                    }}
                    format!("({})/{}",terms.join("+"),if kind==Gauss {256}else{25})
            };
            format!("({})*(P*P*(3-2*P))+({})*(1-P*P*(3-2*P))",blur("a"),blur("b"))
        },
        ZoomIn|ZoomOut|SwirlIn|SwirlOut=>{
            let inward=matches!(kind,ZoomIn|SwirlIn);
            let swirl=matches!(kind,SwirlIn|SwirlOut);
            let transformed=|source:&str,incoming:bool|{
                let scale=match (inward,incoming){(true,false)=>"(1+0.8*(1-P))",(true,true)=>"(0.55+0.45*(1-P))",(false,false)=>"(1-0.45*(1-P))",(false,true)=>"(1.8-0.8*(1-P))"};
                let (dx,dy)=("(X-W/2)","(Y-H/2)");
                let (x,y)=if swirl {
                    let phase=if incoming{"P"}else{"(1-P)"};
                    let sign=if inward!=incoming{1}else{-1};
                    let angle=format!("({sign}*3.141592653589793*{phase}*max(0,1-hypot({dx},{dy})/min(W,H)/0.8))");
                    (format!("W/2+({dx}*cos({angle})-{dy}*sin({angle}))/{scale}"),format!("H/2+({dx}*sin({angle})+{dy}*cos({angle}))/{scale}"))
                }else{(format!("W/2+{dx}/{scale}"),format!("H/2+{dy}/{scale}"))};
                sample(source,&x,&y)
            };
            blend(transformed("a",false),transformed("b",true))
        }
    };
    format!("if(gte(P,1),A,if(lte(P,0),B,({effect})))")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_styles_use_centered_two_axis_diffusion_and_eased_dissolve() {
        for kind in [TransitionKind::Blur, TransitionKind::Gauss] {
            let expr = expression(kind);
            assert!(expr.contains("P*P*(3-2*P)"));
            assert!(expr.contains("16*P*P*(1-P)*(1-P)"));
            assert!(!expr.contains("W*0.04"));
            for axis in ["X", "Y"] {
                for offset in 0..5 {
                    assert!(expr.contains(&format!("{axis}+min(W,H)*0.008*(16*P*P*(1-P)*(1-P))*({offset}-2)")));
                }
            }
            assert!(expr.contains(if kind == TransitionKind::Gauss { "/256" } else { "/25" }));
            assert!(expr.starts_with("if(gte(P,1),A,if(lte(P,0),B,"));
        }
    }
}
