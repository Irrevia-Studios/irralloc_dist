"""Check successful GnuPG verification status against an explicit release key."""
import re


def verified_primary(status, expected):
    records = [line.split()[1:] for line in status.splitlines()
               if line.startswith('[GNUPG:] ')]
    rejected = {'BADSIG', 'ERRSIG', 'EXPSIG', 'EXPKEYSIG', 'REVKEYSIG',
                'SIGEXPIRED', 'KEYREVOKED', 'FAILURE', 'NODATA', 'NO_PUBKEY'}
    if any(record and record[0] in rejected for record in records):
        return False
    for record in records:
        if not record or record[0] != 'VALIDSIG':
            continue
        values = record[1:]
        if len(values) < 9 or not re.fullmatch(r'[0-9A-Fa-f]{40,64}', values[0]):
            continue
        primary = values[9] if len(values) >= 10 else values[0]
        if primary.upper() == expected.upper():
            return True
    return False
