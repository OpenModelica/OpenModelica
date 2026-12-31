"""Write the names of the outputs in ModelStructure, and the outputs that are not there.

usage: FmuOutputs.py <fmu> <output_txt>
"""
import sys
import zipfile
import xml.etree.ElementTree as ET


def outputs(fmu):
    root = ET.fromstring(zipfile.ZipFile(fmu).read("modelDescription.xml"))
    variables = list(root.find("ModelVariables"))
    structure = root.find("ModelStructure")
    if root.get("fmiVersion").startswith("3"):
        names = {v.get("valueReference"): v.get("name") for v in variables}
        listed = [names[o.get("valueReference")] for o in structure.findall("Output")]
    else:
        listed = [variables[int(o.get("index")) - 1].get("name") for o in structure.find("Outputs")]
    expected = [v.get("name") for v in variables if v.get("causality") == "output"]
    return listed, [n for n in expected if n not in listed]


if __name__ == "__main__":
    listed, missing = outputs(sys.argv[1])
    with open(sys.argv[2], "w") as f:
        f.write("outputs: " + " ".join(sorted(listed)) + "\n")
        f.write("missing: " + " ".join(sorted(missing)) + "\n")
