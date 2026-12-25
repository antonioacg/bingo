#!/bin/zsh
# read-photo.sh FOTO   o que o app lê de uma foto, em JSON (serve para criar casos de teste em core/tests/photos)
set -e; here=${0:A:h}; bin=$(mktemp -d)/read-photo
swiftc -parse-as-library $here/../Sources/CardReader.swift $here/read-photo.swift -o $bin
$bin $1
