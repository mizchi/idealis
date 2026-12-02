set -eu
before=$1
after=$2
prefix=$3
for run in 1 2 3; do
  directory="${prefix}-${run}"
  mkdir -p "$directory"
  for index in 0 1 2 3; do
    case $index in
      0 | 3) root=$before ;;
      *) root=$after ;;
    esac
    mkdir "$directory/$index"
    CARGO_TARGET_DIR="$(cd "$directory/$index" && pwd)" "$root/quint-bench" --bench > "$directory/$index/stdout.log"
  done
done
