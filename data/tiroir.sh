#!/usr/bin/bash
# Lanceur de Tiroir (installation par paquet RPM)
case "${1:-}" in
    --direct|--demarrage|--manuel|--appliquer|--retirer)
        exec /usr/bin/python3 /usr/share/tiroir/tiroir_engine.py "$@" ;;
esac
exec /usr/bin/python3 /usr/share/tiroir/app.py "$@"
