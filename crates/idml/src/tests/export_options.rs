use super::*;

const NS: &str = r#"xmlns:idPkg="http://ns.adobe.com/AdobeInDesign/idml/1.0/packaging" DOMVersion="14.0""#;
const PATH: &str = r#"<PathGeometry><GeometryPathType PathOpen="false"><PathPointArray><PathPointType Anchor="0 0" LeftDirection="0 0" RightDirection="0 0"/><PathPointType Anchor="0 90" LeftDirection="0 90" RightDirection="0 90"/><PathPointType Anchor="90 90" LeftDirection="90 90" RightDirection="90 90"/><PathPointType Anchor="90 0" LeftDirection="90 0" RightDirection="90 0"/></PathPointArray></GeometryPathType></PathGeometry>"#;

/// A one-page document with one frame: `label` goes in its properties, `inner` after them.
fn frame_doc(label: &str, inner: &str) -> Document {
    let designmap = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Document {NS} Self="d" StoryList="" Name="a.indd"><idPkg:Graphic src="Resources/Graphic.xml"/><idPkg:Styles src="Resources/Styles.xml"/><Layer Self="L1" Name="Layer 1" Visible="true" Locked="false"/><idPkg:Spread src="Spreads/Spread_sp1.xml"/></Document>"#
    );
    let spread = format!(
        r#"<idPkg:Spread {NS}><Spread Self="sp1" PageCount="1" ItemTransform="1 0 0 1 0 0"><Page Self="p1" GeometricBounds="0 0 600 400" ItemTransform="1 0 0 1 0 -300"/><Rectangle Self="r1" ItemLayer="L1" ItemTransform="1 0 0 1 10 -290"><Properties>{label}{PATH}</Properties>{inner}</Rectangle></Spread></idPkg:Spread>"#
    );
    let bytes = zip_files(&[
        ("designmap.xml", &designmap),
        ("Resources/Graphic.xml", GRAPHIC),
        ("Resources/Styles.xml", STYLES),
        ("Spreads/Spread_sp1.xml", &spread),
    ]);
    import_idml_with(&bytes, &|_| None).unwrap()
}

fn frame(d: &Document) -> pliego_doc::Item {
    (*d.spreads[0].items[0]).clone()
}

fn again(d: &Document) -> Document {
    import_idml_with(&export_idml(d), &|_| None).unwrap()
}

#[test]
fn custom_alt_text_survives_and_text_from_other_sources_is_not_taken() {
    let d = frame_doc(
        "",
        r#"<ObjectExportOption AltTextSourceType="SourceCustom" ActualTextSourceType="SourceXMLStructure" CustomAltText="A &quot;barcode&quot;&#xa;in two lines" ApplyTagType="TagFromStructure"/>"#,
    );
    let want = "A \"barcode\"\nin two lines";
    assert_eq!(frame(&d).alt_text, want);
    assert!(frame(&d).export_options.is_default());
    assert_eq!(frame(&again(&d)).alt_text, want);

    for other in [
        r#"<ObjectExportOption AltTextSourceType="SourceXMLStructure" CustomAltText="stale"/>"#,
        r#"<ObjectExportOption AltTextSourceType="SourceCustom" CustomAltText="$ID/"/>"#,
        "<ObjectExportOption/>",
    ] {
        assert_eq!(frame(&frame_doc("", other)).alt_text, "", "{other}");
    }
    // Nothing set: nothing written.
    assert!(!zip_text(&export_idml(&frame_doc("", "")), "Spreads/").contains("ObjectExportOption"));
}

#[test]
fn object_export_options_round_trip() {
    let d = frame_doc(
        "",
        r#"<ObjectExportOption ApplyTagType="TagArtifact" PreserveAppearanceFromLayout="PreserveAppearanceRasterizeContainer" CustomLayout="true" CustomLayoutType="AlignmentAndSpacing" ImageAlignment="AlignRight" UseImagePageBreak="true" ImagePageBreak="PageBreakBefore"/>"#,
    );
    let want = pliego_doc::ExportOptions { artifact: true, rasterize: true, align: "right".into(), page_break_before: true };
    assert_eq!(frame(&d).export_options, want);
    assert_eq!(frame(&again(&d)).export_options, want);
    // The alignment and the break only count when they are turned on.
    let off = frame_doc(
        "",
        r#"<ObjectExportOption CustomLayout="false" ImageAlignment="AlignLeft" UseImagePageBreak="false" ImagePageBreak="PageBreakBefore"/>"#,
    );
    assert!(frame(&off).export_options.is_default());
}

#[test]
fn script_labels_round_trip() {
    let d = frame_doc(
        r#"<Label><KeyValuePair Key="Label" Value="hero &amp; title"/><KeyValuePair Key="Vendor_key_v1" Value="1"/><KeyValuePair Value="no key"/></Label>"#,
        "",
    );
    for d in [again(&d), d] {
        let it = frame(&d);
        assert_eq!(it.label, "hero & title");
        assert_eq!(it.script_data.into_iter().collect::<Vec<_>>(), [("Vendor_key_v1".to_string(), "1".to_string())]);
    }
}

#[test]
fn a_qr_code_keeps_what_it_encodes() {
    let eps = base64_encode(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 85 85\n%%EOF\n");
    let d = frame_doc(
        "",
        &format!(
            r#"<EPS Self="e1" ItemTransform="1 0 0 1 0 0"><Properties><Contents><![CDATA[{eps}]]></Contents><GraphicBounds Left="0" Top="0" Right="85" Bottom="85"/></Properties><Link Self="k1" LinkResourceURI="file:C:/Temp/QR%20Code1" LinkResourceFormat="$ID/" StoredState="Embedded"/><PlainTextQRCode Self="q1" PlainText="https://example.org/a?b=1&amp;c=2"><Properties><QrCodeSwatch type="string">Black</QrCodeSwatch></Properties></PlainTextQRCode></EPS>"#
        ),
    );
    let qr = |d: &Document| d.assets.values().find_map(|a| a.qr.clone());
    let want = pliego_doc::QrCode { text: "https://example.org/a?b=1&c=2".into(), swatch: "[Black]".into() };
    assert_eq!(qr(&d), Some(want.clone()));
    assert_eq!(qr(&again(&d)), Some(want));
    assert!(zip_text(&export_idml(&d), "Spreads/").contains(r#"<QrCodeSwatch type="string">Black</QrCodeSwatch>"#));
}
