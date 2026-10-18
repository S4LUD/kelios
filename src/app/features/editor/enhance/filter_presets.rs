use kelios_project::{VideoAdjustmentProperty,VideoAdjustments};
use serde::Deserialize;
use std::{collections::{BTreeMap,BTreeSet},sync::OnceLock};

const CATALOG:&str=include_str!("../../../../../assets/filter-presets-64.json");

pub(super) struct FilterPreset {
    pub id:String,
    pub name:String,
    pub category:String,
    pub description:String,
    pub best_for:String,
    pub settings:VideoAdjustments,
}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Catalog {schema_version:u32,title:String,controls:BTreeMap<String,Control>,presets:Vec<SourcePreset>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {min:f64,max:f64,default:f64,unit:String}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct SourcePreset {id:String,name:String,category:String,description:String,best_for:String,adjustments:BTreeMap<String,f64>}

fn parse(source:&str)->Result<Vec<FilterPreset>,String> {
    let catalog:Catalog=serde_json::from_str(source).map_err(|error|error.to_string())?;
    if catalog.schema_version!=1 || catalog.title.is_empty() || catalog.presets.len()!=64
        || catalog.controls.len()!=VideoAdjustmentProperty::ALL.len() {return Err("Invalid filter catalog schema or count".into());}
    for (property,_) in VideoAdjustmentProperty::ALL {
        let key=serde_json::to_value(property).map_err(|error|error.to_string())?;
        let key=key.as_str().ok_or("Invalid property name")?;
        let control=catalog.controls.get(key).ok_or("Missing control")?;
        let (min,max,unit)=if property==VideoAdjustmentProperty::Exposure {(-2.0,2.0,"EV")}
            else {(f64::from(property.minimum()),100.0,"slider")};
        if control.min!=min || control.max!=max || control.default!=0.0 || control.unit!=unit {
            return Err(format!("Unsupported control definition: {key}"));
        }
    }
    let mut ids=BTreeSet::new();
    catalog.presets.into_iter().map(|preset| {
        if preset.id.is_empty() || !preset.id.bytes().all(|byte|byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte==b'-')
            || !ids.insert(preset.id.clone()) || preset.name.trim().is_empty() || preset.category.trim().is_empty()
            || preset.description.trim().is_empty() || preset.best_for.trim().is_empty()
            || preset.adjustments.len()!=catalog.controls.len() {return Err("Invalid preset metadata or adjustment count".into());}
        let mut settings=VideoAdjustments::default();
        for (property,_) in VideoAdjustmentProperty::ALL {
            let key=serde_json::to_value(property).map_err(|error|error.to_string())?;
            let key=key.as_str().ok_or("Invalid property name")?;
            let value=*preset.adjustments.get(key).ok_or("Missing preset adjustment")?;
            let control=&catalog.controls[key];
            if !value.is_finite() || value<control.min || value>control.max
                || (property!=VideoAdjustmentProperty::Exposure && value.fract()!=0.0) {
                return Err(format!("Invalid {key} value in {}",preset.id));
            }
            // Project exposure is stored in 1/50 EV units. Do not interpret
            // the supplied EV as the editor's -100..100 integer slider.
            let stored=if property==VideoAdjustmentProperty::Exposure {(value*50.0).round()}else{value};
            settings.set(property,stored as i16);
        }
        if !settings.valid() {return Err(format!("Invalid preset {}",preset.id));}
        Ok(FilterPreset {id:preset.id,name:preset.name,category:preset.category,description:preset.description,best_for:preset.best_for,settings})
    }).collect()
}

pub(super) fn presets()-> &'static [FilterPreset] {
    static PRESETS:OnceLock<Vec<FilterPreset>>=OnceLock::new();
    PRESETS.get_or_init(|| {
        let neutral=VideoAdjustments::default();
        let mut presets=[("original","Original",neutral),
            ("warm","Warm",VideoAdjustments {warmth:28,vibrance:10,..neutral}),
            ("cool","Cool",VideoAdjustments {warmth:-28,contrast:8,..neutral}),
            ("vivid","Vivid",VideoAdjustments {vibrance:35,saturation:15,contrast:12,..neutral}),
            ("soft","Soft",VideoAdjustments {contrast:-18,fade:12,highlights:-15,..neutral}),
            ("black-white","Black & White",VideoAdjustments {saturation:-100,contrast:12,..neutral})]
            .into_iter().map(|(id,name,settings)|FilterPreset {id:id.into(),name:name.into(),category:"Essentials".into(),
                description:if id=="original" {"Reset adjustments on this target".into()} else {format!("{name} look")},best_for:String::new(),settings}).collect::<Vec<_>>();
        // This is immutable bundled data, validated by the regression suite.
        presets.extend(parse(CATALOG).expect("Bundled filter preset catalog must be valid"));
        presets
    })
}

pub(super) fn matches(preset:&FilterPreset,category:&str,query:&str)->bool {
    if preset.id=="original" {return true;}
    (category=="all" || preset.category==category) && format!("{} {} {} {}",preset.name,preset.category,preset.description,preset.best_for)
        .to_lowercase().contains(&query.trim().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_supplied_preset_and_control_is_preserved_with_ev_conversion() {
        let source:Catalog=serde_json::from_str(CATALOG).unwrap();
        let imported=parse(CATALOG).unwrap();
        let all=presets();
        assert_eq!(all.len(),70);
        assert!(all[0].settings.neutral());
        let mut categories=BTreeMap::<_,usize>::new();
        for (expected,actual) in source.presets.iter().zip(&imported) {
            assert_eq!((&actual.id,&actual.name,&actual.category,&actual.description,&actual.best_for),
                (&expected.id,&expected.name,&expected.category,&expected.description,&expected.best_for));
            *categories.entry(actual.category.as_str()).or_default()+=1;
            assert!(all.iter().any(|preset|preset.id==actual.id && preset.settings==actual.settings));
            for (property,_) in VideoAdjustmentProperty::ALL {
                let key=serde_json::to_value(property).unwrap();
                let original=expected.adjustments[key.as_str().unwrap()];
                let stored=f64::from(actual.settings.get(property));
                if property==VideoAdjustmentProperty::Exposure {assert!((stored/50.0-original).abs()<=0.01000001);}
                else {assert_eq!(stored,original);}
            }
        }
        assert_eq!(categories.len(),8);
        assert!(categories.values().all(|count|*count==8));
        assert_eq!(imported[0].settings.exposure,-5);
        assert_eq!(imported[1].settings.exposure,8);
        assert_eq!(all.iter().map(|preset|&preset.id).collect::<BTreeSet<_>>().len(),70);
    }
    #[test]
    fn corrupt_or_unsupported_catalog_entries_are_rejected_not_silently_dropped() {
        let valid:serde_json::Value=serde_json::from_str(CATALOG).unwrap();
        for mutation in ["duplicate","missing","unknown","range","fraction","version","controls"] {
            let mut broken=valid.clone();
            match mutation {
                "duplicate"=>broken["presets"][1]["id"]=broken["presets"][0]["id"].clone(),
                "missing"=>{broken["presets"][0]["adjustments"].as_object_mut().unwrap().remove("grain");},
                "unknown"=>broken["presets"][0]["adjustments"]["unsupported"]=1.into(),
                "range"=>broken["presets"][0]["adjustments"]["exposure"]=3.into(),
                "fraction"=>broken["presets"][0]["adjustments"]["grain"]=0.5.into(),
                "version"=>broken["schemaVersion"]=2.into(),
                _=>broken["controls"]["exposure"]["unit"]="slider".into(),
            }
            assert!(parse(&broken.to_string()).is_err(),"{mutation}");
        }
    }
    #[test]
    fn category_and_search_keep_original_available_for_reset() {
        let all=presets();
        assert!(matches(&all[0],"Cinematic","not-a-preset"));
        assert_eq!(all.iter().filter(|preset|matches(preset,"Cinematic","")).count(),9);
        assert_eq!(all.iter().filter(|preset|matches(preset,"all","  TEAL & EMBER  ")).count(),2);
        assert!(!matches(&all[6],"Black & White",""));
    }
}
