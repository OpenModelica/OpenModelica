#!/usr/bin/env python3
"""Check generated nonlinear metadata without executing FMUs."""

import argparse
import itertools
import json
from pathlib import Path
import re
import struct
import zipfile

if not __debug__:
    raise RuntimeError("Run this regression with Python assertions enabled")

# Rows list the nonlinear iteration-variable indices for each residual.
# ScalarLocal NLS3: [x, lambda], with a conservative dense pattern.
# Asym3 NLS7: [x, z, y]; NLS14: [z, x, y].
EXPECTED = {
    "ScalarLocal": {3: (2, [[0, 1]]), 5: None},
    "Asym3": {7: (3, [[1], [0, 2], [2]]), 14: (3, [[1, 2], [0], [2]])},
}


def encode(groups):
    offsets = list(itertools.accumulate([0] + [len(group) for group in groups]))
    indices = [index for group in groups for index in group]
    return offsets, indices


def expected_metadata(nvars, rows):
    variable_groups = [
        [i for i, row in enumerate(rows) if j in row] for j in range(nvars)
    ]
    index_var, columns = encode(variable_groups)
    index_eqn, row_indices = encode(rows)
    return {
        "numberOfVars": nvars,
        "numberOfEqns": len(rows),
        "numberOfNonlinear": len(row_indices),
        "indexVar": index_var,
        "indexEqn": index_eqn,
        "columns": columns,
        "rows": row_indices,
    }


# OMCI v3 layout from SerializeInitBin.write/jacobian/nonlinearSystem.
# Offsets in the Jacobian and nonlinear-system records index SECTION_INDICES,
# not bytes. Strings are offsets into the NUL-terminated STRINGS section.
def inspect_binary(data, model):
    assert len(data) >= 8 and data[:4] == b"OMCI", (model, "init magic")
    version, count = struct.unpack_from("<HH", data, 4)
    assert version == 3 and 0 < count <= 25, (model, "init version/sections", version, count)
    header_end = 8 + 12 * count
    assert header_end <= len(data), (model, "truncated header")
    sections = {}
    ranges = []
    for i in range(count):
        sid, width, offset, size = struct.unpack_from("<HHII", data, 8 + 12 * i)
        assert 1 <= sid <= 25 and sid not in sections, (model, "section ID", sid)
        assert offset >= (header_end + 7) // 8 * 8 and offset % 8 == 0
        assert size > 0 and offset + size <= len(data), (model, "section bounds", sid)
        assert width == 0 or size % width == 0, (model, "section width", sid)
        sections[sid] = (width, data[offset:offset + size])
        ranges.append((offset, offset + size))
    ranges.sort()
    assert all(a[1] <= b[0] for a, b in zip(ranges, ranges[1:])), (model, "overlap")

    def records(sid, width):
        actual_width, contents = sections[sid]
        assert actual_width == width, (model, "record width", sid, actual_width)
        return list(struct.iter_unpack("<" + "I" * (width // 4), contents))

    strings = sections[1][1]

    def string_at(offset):
        assert offset < len(strings) and (offset == 0 or strings[offset - 1] == 0)
        end = strings.find(b"\0", offset)
        assert end >= 0, (model, "unterminated string", offset)
        return strings[offset:end].decode("utf-8")

    indices = [row[0] for row in records(18, 4)]
    jacobians = {}
    for row in records(17, 36):
        name = string_at(row[0])
        assert name not in jacobians, (model, "duplicate Jacobian", name)
        jacobians[name] = row
    systems = {}
    for row in records(19, 40):
        eq = row[0]
        assert eq not in systems, (model, "duplicate NLS", eq)
        systems[eq] = row
    assert systems.keys() == EXPECTED[model].keys(), (model, "binary NLS IDs", list(systems))

    result = {}
    for eq, case in EXPECTED[model].items():
        nls = systems[eq]
        assert nls[4] & 4, (model, eq, "static data is not in init file")
        name = string_at(nls[2])
        jac = jacobians.get(name)
        if case is None:
            # Serializer may omit the Jacobian entry if neither pattern exists.
            assert jac is None or jac[5:8] == (0, 0, 0), (model, eq, "unexpected nonlinear pattern")
            result[str(eq)] = {"absent": True, "correct": True}
            continue
        assert jac is not None, (model, eq, "missing Jacobian", name)
        nv, ne, nnz, start = jac[5:9]
        sizes = (nv + 1, ne + 1, nnz, nnz)
        assert start + sum(sizes) <= len(indices), (model, eq, "nonlinear indices bounds")
        actual = dict(numberOfVars=nv, numberOfEqns=ne, numberOfNonlinear=nnz)
        for field, size in zip(("indexVar", "indexEqn", "columns", "rows"), sizes):
            actual[field] = indices[start:start + size]
            start += size
        expected = expected_metadata(*case)
        result[str(eq)] = {"correct": actual == expected, "actual": actual, "expected": expected,
                           "representation": "OMCI-v3", "overread_fields": []}
    return result


def inspect(path, model):
    with zipfile.ZipFile(path) as archive:
        assert archive.testzip() is None
        assert len(archive.namelist()) == len(set(archive.namelist()))
        source = archive.read(f"sources/{model}_02nls.c").decode()
        init_name = f"resources/{model}_init.bin"
        if init_name in archive.namelist():
            # These scalar fixtures use the static initialization-file path.
            init_data = archive.read(init_name)
            if init_data.startswith(b"OMCI"):
                return inspect_binary(init_data, model)
            # Older FMU initialization format does not contain NLS metadata.
            assert init_data.startswith(b"OMCFMUI\0"), (model, "unknown init format")

    initializers = {
        int(index): body
        for index, body in re.findall(
            r"void initializeNonlinearPatternNLS(\d+)\([^\n]*\)\n\{(.*?)\n\}",
            source,
            re.S,
        )
    }
    assert initializers.keys() == EXPECTED[model].keys(), (model, list(initializers))
    result = {}
    for index, case in EXPECTED[model].items():
        body = initializers[index]
        if case is None:
            assert "no nonlinear pattern available" in body and "malloc" not in body
            result[str(index)] = {"absent": True, "correct": True}
            continue

        expected = expected_metadata(*case)
        actual = {
            key: int(re.search(rf"->{key} = (\d+);", body)[1])
            for key in ("numberOfVars", "numberOfEqns", "numberOfNonlinear")
        }
        lengths = {}
        copies = {}
        for field, name in (
            ("indexVar", "index_var"),
            ("indexEqn", "index_eqn"),
            ("columns", "columns"),
            ("rows", "rows"),
        ):
            array = re.search(rf"const int {name}\[([\d+]+)\] = \{{([^}}]*)\}};", body)
            assert array is not None, (model, index, field, "missing array")
            values = [int(value) for value in array[2].split(",") if value.strip()]
            lengths[field] = sum(map(int, array[1].split("+")))
            assert lengths[field] == len(values)
            copy = re.search(
                rf"memcpy\(inSysData->nonlinearPattern->{field}, {name}, "
                r"\(?([\d+]+)\)?\*sizeof\(unsigned int\)\);",
                body,
            )
            assert copy is not None, (model, index, field, "missing copy")
            copies[field] = sum(map(int, copy[1].split("+")))
            actual[field] = list(itertools.accumulate(values)) if field.startswith("index") else values

        expected_lengths = {key: len(expected[key]) for key in lengths}
        correct = actual == expected and lengths == copies == expected_lengths
        result[str(index)] = {
            "correct": correct,
            "actual": actual,
            "expected": expected,
            "array_lengths": lengths,
            "copy_lengths": copies,
            "overread_fields": [key for key in copies if copies[key] > lengths[key]],
        }
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("expect", choices=["original", "corrected"])
    args = parser.parse_args()
    results = {
        model: inspect(args.directory / f"{model}.fmu", model) for model in EXPECTED
    }
    for model, records in results.items():
        for index, record in records.items():
            expected_correct = args.expect == "corrected" or record.get("absent", False)
            assert record["correct"] == expected_correct, (model, index, record)
    scalar = results["ScalarLocal"]["3"]
    # The binary serializer pads the malformed original vectors, so it has
    # incorrect values rather than the C initializer's memcpy overread.
    expected_overreads = ["indexEqn"] if args.expect == "original" and scalar.get("representation") != "OMCI-v3" else []
    assert results["ScalarLocal"]["3"]["overread_fields"] == expected_overreads
    assert all(not record.get("overread_fields") for record in results["Asym3"].values())
    print(json.dumps(results, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
