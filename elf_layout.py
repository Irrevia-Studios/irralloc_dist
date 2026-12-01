"""Read private fixture geometry from the exact linked ELF, including randomized fields."""
import json
import struct
import subprocess
from itertools import pairwise
from validation import require


def read_layout(binary, env):
    raw = binary.read_bytes()
    if len(raw) < 64 or raw[:6] != b'\x7fELF\x02\x01' or struct.unpack_from('<H', raw, 18)[0] != 62:
        raise SystemExit('Layout inspection requires little-endian x86-64 ELF')
    symbols = subprocess.check_output([env['NM'], '--defined-only', str(binary)], text=True)
    addresses = {line.split()[-1]: int(line.split()[0], 16)
                 for line in symbols.splitlines() if len(line.split()) == 3}
    require({'irralloc_internal_layout', 'irralloc_type_policy_page'} <= addresses.keys(),
            'Missing private layout symbols; use the unstripped build companion')
    address = addresses['irralloc_internal_layout']
    phoff = struct.unpack_from('<Q', raw, 32)[0]
    phsize, phnum = struct.unpack_from('<HH', raw, 54)
    require(phsize == 56 and phoff + phsize * phnum <= len(raw), 'Invalid ELF program headers')
    values = None
    for index in range(phnum):
        kind, _, offset, base, _, size, _, _ = struct.unpack_from('<IIQQQQQQ', raw, phoff + index * phsize)
        if kind == 1 and base <= address and address + 56 <= base + size:
            require(offset + address - base + 56 <= len(raw), 'Truncated private layout record')
            values = struct.unpack_from('<7Q', raw, offset + address - base)
            break
    if values is None or values[0] != 2:
        raise SystemExit('Missing or unsupported private layout record')
    _, shared, writer, choice, region_size, region_align, owner = values
    page = addresses['irralloc_type_policy_page']
    require(page % 4096 == 0, 'Validation failed: page % 4096 == 0')
    fields = sorted((offset, width) for offset, width in ((shared, 8), (writer, 8), (owner, 4)))
    require(all(offset % width == 0 and offset + width <= 4096 for offset, width in fields),
            'Misaligned or out-of-bounds policy descriptor field')
    require(all(left + width <= right for (left, width), (right, _) in pairwise(fields)),
            'Overlapping policy descriptor fields')
    # Choice is in a different mapping from the policy descriptor.
    require(choice < 4096, 'Out-of-bounds policy choice field')
    require(0 < region_align <= 4096 and region_align.bit_count() == 1
            and region_size > 0 and region_size % region_align == 0,
            'Invalid region size or alignment')
    return dict(policy_page=page, shared=shared, writer=writer, choice=choice, owner=owner,
                region_size=region_size, region_align=region_align)


def fixture_defines(layout):
    return ['-DTEST_POLICY_' + name.upper() + '=' + str(layout[name])
            for name in ('shared', 'writer', 'choice', 'owner')]


def allocated_sections(path, listing):
    """Compare ordered allocated sections while allowing stripping to move file offsets."""
    raw = path.read_bytes()
    [elf] = json.loads(listing)
    sections = []
    for entry in elf['Sections']:
        section = entry['Section']
        flags = section['Flags']['Value']
        if not flags & 2:  # SHF_ALLOC
            continue
        name = section['Name']['Name']
        kind = section['Type']['Value']
        address, offset, size = (section[key] for key in ('Address', 'Offset', 'Size'))
        contents = b''
        if kind != 8:  # SHT_NOBITS occupies memory without file bytes.
            require(0 <= offset <= len(raw) and 0 <= size <= len(raw) - offset,
                    f'Invalid file extent for allocated ELF section {name}')
            contents = raw[offset:offset + size]
        sections.append((name, kind, flags, address, size, section['AddressAlignment'],
                         section['EntrySize'], contents))
    require(sections, 'Missing allocated ELF sections')
    return sections
