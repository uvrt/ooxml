- One home for records of placed values and the parts an edit releases: a text's facts and labels follow
  an edit by `ooxml_provenance::facts` for every format (moved from the Word model), and relationships an
  edit stopped using are released with the parts only they led to by `ooxml_opc::release` (moved from
  Word's editing crate); a part copied beside itself (`ooxml_opc::write::with_copy`). A deck keeps its
  records in its shapes' tags parts as pptx-agent 0.1 does (`ooxml_slides::provenance`), and a deck edit
  settles: the relationships the parts it changed stopped using are released.
