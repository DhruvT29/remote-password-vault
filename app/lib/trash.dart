import 'package:flutter/material.dart';

import 'ui.dart';

/// Trash (F6). Owned by team A; a placeholder until then.
class TrashPage extends StatefulWidget {
  const TrashPage({super.key});

  @override
  State<TrashPage> createState() => TrashPageState();
}

class TrashPageState extends State<TrashPage> {
  @override
  Widget build(BuildContext context) => const ComingSoon('Trash arrives in F6');
}
