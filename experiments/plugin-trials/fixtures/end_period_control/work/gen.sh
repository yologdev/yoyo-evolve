#!/bin/sh
# Write out.txt from items.txt: a header line, one line per item, then the closing line.
{
  echo "ITEMS"
  while IFS= read -r item; do
    echo "$item"
  done < items.txt
  echo "END."
} > out.txt
