#!/bin/sh
# Append the guest prompt to an interactive Bash launch, leaving host PS1 alone.
set -eu
dir=$(dirname "$0")
IFS= read -r prompt < "$dir/interactive.env"
exec "${TSTART:-tstart}" "$@" --env "$prompt"
