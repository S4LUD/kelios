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
        // The joined stream receives a dense animated Gaussian in the graph.
        // Blurring this eased mixture equals mixing equally blurred endpoints.
        Blur=>"A*(P*P*(3-2*P))+B*(1-P*P*(3-2*P))".into(),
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
    fn blur_uses_an_eased_dissolve_with_exact_endpoints() {
        let expr=expression(TransitionKind::Blur);
        assert!(expr.contains("P*P*(3-2*P)"));
        assert!(!expr.contains("a0("),"Sparse, widely spaced source taps must not approximate Gaussian blur");
        assert!(expr.starts_with("if(gte(P,1),A,if(lte(P,0),B,"));
    }
}
