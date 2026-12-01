"""Validation shared by build/evidence drivers, including optimized Python."""
import json


def require(condition, message):
    if not condition:
        raise SystemExit(str(message))


def completed_configuration(directory):
    """Validate the build before a verifier reads inputs or creates fixtures."""
    try:
        marker = json.loads((directory / 'build-complete.json').read_text())
        require(marker.get('complete') is True and marker.get('lto') == 'deferred-full',
                'Complete build.py with the deferred full-LTO pipeline before verification')
        require((directory / 'libirralloc.so').is_file(),
                'Completed build is missing libirralloc.so; rebuild before verification')
        configuration = json.loads((directory / 'configuration.json').read_text())
        require(isinstance(configuration, dict), 'Build configuration must be an object')
        return configuration
    except (OSError, ValueError, AttributeError) as error:
        raise SystemExit('Complete build.py before verification: ' + str(error)) from error
