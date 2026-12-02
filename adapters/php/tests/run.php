<?php

declare(strict_types=1);

require_once __DIR__ . '/lib.php';

foreach (glob(__DIR__ . '/*Test.php') ?: [] as $file) {
    require $file;
}

exit(run_tests());
